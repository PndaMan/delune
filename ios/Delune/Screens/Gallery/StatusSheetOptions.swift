import SwiftUI

// Design options for the status sheets, drawn for the owner to pick from (`StatusOptions`). Demo
// only: the host presents nothing outside `-demo-screen sheet-a…`, and the shipping sheet
// (`HuntDetailView`) is untouched. Each option reads only what the app already has: the hunt, its
// download's files, and `HuntSheetPlan`.

/// The option sheet that's up, over the tabs like `HuntSheets`.
@MainActor
@Observable
final class StatusOptionSheets {
    @OnePerLaunch static var shared = StatusOptionSheets()
    var open: Hunt?
}

private struct StatusOptionHost: ViewModifier {
    @State private var sheets = StatusOptionSheets.shared

    func body(content: Content) -> some View {
        content.fittedSheet(item: $sheets.open) { hunt in
            StatusOptionSheet(hunt: hunt, option: DemoMode.statusOption?.option ?? .a1,
                              state: DemoMode.statusOption?.state ?? .busy)
        }
    }
}

extension View {
    /// Where the status sheet options present, in the demo only.
    func statusOptionHost() -> some View { modifier(StatusOptionHost()) }
}

/// What every option draws from: the state in a few values the app really has.
private struct SheetFacts {
    let hunt: Hunt
    let job: DownloadJob?
    let plan: HuntSheetPlan
    let state: StatusOptions.State

    var progress: StatusProgress? { job?.trackProgress }
    var fraction: Double { progress?.fraction ?? 0 }
    var place: Int? { job?.waitingForSlot }
    var peer: String? { job.map(\.username) }
    var quality: String? { hunt.attempts.last?.qualityLabel }
    var tint: Color {
        switch state {
        case .busy, .waiting: .brand
        case .pick, .missed: .warning
        case .failed: .danger
        case .done: .statusGood
        }
    }
    var symbol: String {
        switch state {
        case .busy: "arrow.down"
        case .waiting: "clock"
        case .pick: "hand.point.up.left.fill"
        case .missed: "questionmark"
        case .failed: StatusLook.failedSymbol
        case .done: "checkmark"
        }
    }
    /// The state in a word or two; a failure in its one sentence.
    var title: String {
        switch state {
        case .busy: "Downloading"
        case .waiting: "Waiting"
        case .pick: "Pick a copy"
        case .missed, .failed: plan.title
        case .done: "Ready for review"
        }
    }
    /// The number that says how far: tracks, place in line, copies, tries.
    var count: String? {
        switch state {
        case .busy: progress?.count
        case .waiting: place.map { "\(Self.ordinal($0)) in line" }
        case .pick: "\(hunt.options.count)"
        case .missed: plan.triedCount > 0 ? "\(plan.triedCount) tried" : nil
        case .failed: nil
        case .done: progress.map { "\($0.total) tracks" }
        }
    }
    var button: (title: String, symbol: String)? {
        switch state {
        case .busy, .waiting, .pick: nil
        case .missed: ("Search again", "arrow.clockwise")
        case .failed: ("Try again", "arrow.clockwise")
        case .done: ("Review", "tray")
        }
    }

    static func ordinal(_ n: Int) -> String {
        let suffix = (11...13).contains(n % 100) ? "th" : [1: "st", 2: "nd", 3: "rd"][n % 10] ?? "th"
        return "\(n)\(suffix)"
    }
}

/// One option's sheet: the bar (close x and ⋯) as today, then the option's content.
private struct StatusOptionSheet: View {
    let hunt: Hunt
    let option: StatusOptions.Option
    let state: StatusOptions.State
    @Environment(AppModel.self) private var app

    private var facts: SheetFacts {
        let job = hunt.downloadId.flatMap { app.downloads.job(id: $0) ?? DemoFixtures.job($0) }
        return SheetFacts(hunt: hunt, job: job,
                          plan: HuntSheetPlan(hunt: hunt, me: app.me, fetchWith: app.getting.fetchWith, job: job),
                          state: state)
    }

    var body: some View {
        let facts = facts
        NavigationStack {
            FittedSheetScroll {
                Group {
                    switch option {
                    case .a2: CoverFirst(facts: facts)
                    case .a3: TracksAsStatus(facts: facts)
                    default: Tightened(facts: facts)
                    }
                }
                .padding(.horizontal, Spacing.page)
                .padding(.top, Spacing.xs)
                .padding(.bottom, Spacing.l)
            }
            .nightSky()
            .sheetCloseButton()
            .toolbar {
                if !facts.plan.menu.isEmpty {
                    ToolbarItem(placement: .topBarTrailing) {
                        MoreMenu { HuntMenuItems(items: facts.plan.menu, run: { _ in }) }
                    }
                }
            }
        }
    }
}

// MARK: Shared pieces

/// The sheet's one big button.
private struct BigButton: View {
    let title: String
    let symbol: String

    var body: some View {
        Button {} label: {
            Label(title, systemImage: symbol)
                .font(.plex(.bodyMedium))
                .lineLimit(1)
                .frame(maxWidth: .infinity)
        }
        .buttonStyle(.glassProminent)
        .tint(.brand)
        .controlSize(.large)
    }
}

/// A copy to pick, with its own small Get (today's row).
private struct CopyRow: View {
    let option: HuntOption

    var body: some View {
        let candidate = option.candidate
        HStack(spacing: Spacing.s) {
            SharerDot(username: candidate.username)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                (Text(candidate.qualityText).foregroundStyle(candidate.tier.color).fontWeight(.semibold)
                    + Text("  \(option.matched) of \(option.expected)").foregroundStyle(.inkSecondary))
                    .font(.plex(.body))
                    .monospacedDigit()
                    .lineLimit(1)
                Text(option.problems.first ?? candidate.username)
                    .font(.plex(.footnote))
                    .foregroundStyle(.warning)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            Button {} label: { Text("Get").font(.plex(.detail, weight: .semibold)) }
                .buttonStyle(.glass)
                .tint(.brand)
                .controlSize(.small)
        }
        .padding(.vertical, Spacing.s)
    }
}

private struct CopyList: View {
    let options: [HuntOption]

    var body: some View {
        VStack(spacing: 0) {
            ForEach(Array(options.enumerated()), id: \.element.id) { index, option in
                if index > 0 { Divider() }
                CopyRow(option: option)
            }
        }
    }
}

/// The state's mark in a filled circle: the one place its colour lives.
private struct StateBadge: View {
    let facts: SheetFacts
    var size: CGFloat = 26

    var body: some View {
        Image(systemName: facts.symbol)
            .font(.system(size: size * 0.48, weight: .bold))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(facts.tint, in: Circle())
            .overlay(Circle().stroke(Color.ground, lineWidth: 2.5))
    }
}

// MARK: A1, today's sheet tightened

/// Today's shape: small cover, title, one status line, one button. The cover carries the state
/// (a ring while it downloads, a badge otherwise), the status line ends in its number, and a
/// failure turns the line red with no spinner or bar anywhere near it.
private struct Tightened: View {
    let facts: SheetFacts

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.l) {
            HStack(spacing: Spacing.s) {
                cover
                VStack(alignment: .leading, spacing: Spacing.hair) {
                    Text(facts.hunt.album)
                        .plexStyle(.headline)
                        .foregroundStyle(.ink)
                        .lineLimit(2)
                    Text(facts.hunt.artist)
                        .font(.plex(.detail))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            statusLine
            if facts.state == .pick { CopyList(options: facts.hunt.options) }
            if let button = facts.button { BigButton(title: button.title, symbol: button.symbol) }
        }
    }

    private var cover: some View {
        HuntArtwork(hunt: facts.hunt, size: 72, progress: facts.state == .busy ? facts.fraction : nil)
            .saturation(facts.state == .failed ? 0 : 1)
            .overlay(alignment: .bottomTrailing) {
                if facts.state != .busy {
                    StateBadge(facts: facts, size: 24).offset(x: 6, y: 6)
                }
            }
    }

    private var statusLine: some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
            Text(facts.title)
                .font(.plex(.rowTitle, weight: .semibold))
                .foregroundStyle(facts.state == .failed || facts.state == .missed ? facts.tint : .ink)
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: Spacing.xs)
            if let count = facts.count {
                Text(count)
                    .font(.plex(.rowTitle, weight: .medium))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
            }
        }
    }
}

// MARK: A2, cover first

/// The album's cover big in the middle, the state drawn around it: a ring that fills while it
/// downloads, a dashed ring while it waits, the cover greyed under a red mark when it failed, a
/// green ring and tick when it's done. One big number under the title, then the one button.
private struct CoverFirst: View {
    let facts: SheetFacts
    private let side: CGFloat = 176

    var body: some View {
        VStack(spacing: Spacing.l) {
            cover
            VStack(spacing: Spacing.hair) {
                Text(facts.hunt.album)
                    .plexStyle(.headline)
                    .foregroundStyle(.ink)
                    .multilineTextAlignment(.center)
                    .lineLimit(2)
                Text(facts.hunt.artist)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            state
            if facts.state == .pick { CopyList(options: facts.hunt.options) }
            if let button = facts.button { BigButton(title: button.title, symbol: button.symbol) }
        }
        .frame(maxWidth: .infinity)
        .padding(.top, Spacing.xs)
    }

    private var cover: some View {
        let ringWidth: CGFloat = 5
        return ZStack {
            Circle()
                .stroke(Color.ink.opacity(0.12), lineWidth: ringWidth)
            switch facts.state {
            case .busy:
                Circle()
                    .trim(from: 0, to: max(0.02, facts.fraction))
                    .stroke(facts.tint, style: StrokeStyle(lineWidth: ringWidth, lineCap: .round))
                    .rotationEffect(.degrees(-90))
            case .waiting:
                Circle()
                    .stroke(facts.tint.opacity(0.7), style: StrokeStyle(lineWidth: ringWidth, lineCap: .round, dash: [2, 12]))
            default:
                Circle().stroke(facts.tint, lineWidth: ringWidth)
            }
            HuntArtwork(hunt: facts.hunt, size: side - 34)
                .saturation(facts.state == .failed || facts.state == .missed ? 0 : 1)
                .opacity(facts.state == .failed || facts.state == .missed ? 0.55 : 1)
                .clipShape(Circle())
            if facts.state != .busy {
                StateBadge(facts: facts, size: 40)
                    .offset(x: side * 0.34, y: side * 0.34)
            }
        }
        .frame(width: side, height: side)
    }

    /// The big number, or the one sentence when there's no number to give.
    @ViewBuilder
    private var state: some View {
        switch facts.state {
        case .busy, .waiting, .done, .pick:
            VStack(spacing: Spacing.hair) {
                Text(bigNumber)
                    .plexStyle(.display)
                    .monospacedDigit()
                    .foregroundStyle(facts.state == .done ? Color.statusGood : .ink)
                    .contentTransition(.numericText())
                Text(underNumber)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
        case .missed, .failed:
            Text(facts.title)
                .font(.plex(.rowTitle, weight: .semibold))
                .foregroundStyle(facts.tint)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var bigNumber: String {
        switch facts.state {
        case .busy: facts.progress.map { "\($0.done) of \($0.total)" } ?? "…"
        case .waiting: facts.place.map(SheetFacts.ordinal) ?? "…"
        case .pick: "\(facts.hunt.options.count) copies"
        default: facts.progress.map { "\($0.total) of \($0.total)" } ?? "Done"
        }
    }

    private var underNumber: String {
        switch facts.state {
        case .busy: [facts.peer, facts.quality].compactMap { $0 }.joined(separator: ", ")
        case .waiting: "in line at \(facts.peer ?? "Soulseek")"
        case .pick: "to pick from"
        default: "ready for review"
        }
    }
}

// MARK: A3, the tracks are the status

/// A short header with the state in one line and its number, then the album's own tracks, each
/// marked where it is: a tick when it's in, a ring on the one coming in, dim while waiting. With
/// nothing downloading, the rows are what there is to act on: copies to pick, or the copies tried
/// and why, under a red or orange line.
private struct TracksAsStatus: View {
    let facts: SheetFacts

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.m) {
            HStack(spacing: Spacing.s) {
                HuntArtwork(hunt: facts.hunt, size: CoverSize.row)
                VStack(alignment: .leading, spacing: Spacing.hair) {
                    Text(facts.hunt.album)
                        .plexStyle(.headline)
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    HStack(spacing: Spacing.xxs) {
                        Image(systemName: facts.symbol)
                            .font(.glyph(.detail, weight: .bold))
                        Text(facts.title).lineLimit(1)
                        if let count = facts.count, facts.state != .done {
                            Spacer(minLength: Spacing.xs)
                            Text(count).monospacedDigit().foregroundStyle(.inkSecondary)
                        }
                    }
                    .font(.plex(.detail, weight: .semibold))
                    .foregroundStyle(facts.tint)
                }
                Spacer(minLength: 0)
            }
            if let button = facts.button, facts.state == .failed {
                BigButton(title: button.title, symbol: button.symbol)
            }
            rows
            if let button = facts.button, facts.state != .failed {
                BigButton(title: button.title, symbol: button.symbol)
            }
        }
    }

    @ViewBuilder
    private var rows: some View {
        switch facts.state {
        case .busy, .waiting, .done:
            VStack(spacing: 0) {
                ForEach(Array(trackRows.enumerated()), id: \.offset) { index, row in
                    if index > 0 { Divider().padding(.leading, 32) }
                    trackRow(number: index + 1, title: row.title, file: row.file)
                }
            }
        case .pick:
            CopyList(options: facts.hunt.options)
        case .missed:
            VStack(spacing: 0) {
                ForEach(Array(facts.plan.tried.enumerated()), id: \.offset) { index, group in
                    if index > 0 { Divider() }
                    HStack(alignment: .firstTextBaseline, spacing: Spacing.s) {
                        Image(systemName: "xmark")
                            .font(.glyph(.footnote, weight: .bold))
                            .foregroundStyle(.inkTertiary)
                        Text(group.names.joined(separator: ", "))
                            .font(.plex(.body))
                            .foregroundStyle(.ink)
                            .lineLimit(1)
                        Spacer(minLength: Spacing.s)
                        Text(group.why.isEmpty ? "found nothing" : group.why)
                            .font(.plex(.footnote))
                            .foregroundStyle(.inkSecondary)
                            .lineLimit(1)
                    }
                    .padding(.vertical, Spacing.s)
                }
            }
        case .failed:
            EmptyView()
        }
    }

    private var trackRows: [(title: String, file: JobFile?)] {
        let files = facts.job?.files.filter { JobDescription.isAudio($0.name) } ?? []
        if !facts.hunt.tracks.isEmpty {
            return facts.hunt.tracks.enumerated().map { index, track in
                (track.title, index < files.count ? files[index] : nil)
            }
        }
        return files.map { (Format.trackTitle($0.name), $0) }
    }

    private func trackRow(number: Int, title: String, file: JobFile?) -> some View {
        let status = file?.status ?? .waiting
        let done = status == .done
        let moving = status == .transferring
        return HStack(spacing: Spacing.s) {
            Text("\(number)")
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
                .frame(width: 20, alignment: .trailing)
            Text(title)
                .font(.plex(.body))
                .foregroundStyle(done || moving ? Color.ink : .inkTertiary)
                .lineLimit(1)
            Spacer(minLength: Spacing.xs)
            if done {
                Image(systemName: "checkmark")
                    .font(.glyph(.footnote, weight: .bold))
                    .foregroundStyle(Color.statusGood)
            } else if moving, let file, file.size > 0 {
                FillRing(progress: Double(file.bytes) / Double(file.size), size: 16)
            } else if status == .failed {
                Image(systemName: StatusLook.failedSymbol)
                    .font(.glyph(.footnote))
                    .foregroundStyle(Color.danger)
            }
        }
        .padding(.vertical, 7)
    }
}
