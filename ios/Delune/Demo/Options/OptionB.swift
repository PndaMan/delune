import SwiftUI

// Flow B's library: 1,512 albums, 640 read when `working`, 14 to fix when `start`, none when `done`.

extension OptionScreen.Phase {
    /// How far each check has got, in a check of the whole library.
    fileprivate var read: Double { 640.0 / 1512.0 }
}

/// Never played, Storage and Upgrades: facts, not problems, the same in every option.
private struct OptionFacts: View {
    var body: some View {
        NavigationLink(value: SettingsRoute.unplayed) {
            SettingsLabel(title: "Never played", systemImage: "moon.zzz", value: "214")
        }
        .flatListRow()
        NavigationLink(value: SettingsRoute.unplayed) {
            SettingsLabel(title: "Upgrades", systemImage: "arrow.up.circle", value: "37")
        }
        .flatListRow()
        NavigationLink(value: SettingsRoute.storage) {
            SettingsLabel(title: "Storage", systemImage: "internaldrive", value: "612 GB")
        }
        .flatListRow()
    }
}

/// "Fix on its own", as today's Library page has it.
private struct OptionAutoFix: View {
    @State private var on = false

    var body: some View {
        SettingsToggle(title: "Fix on its own", isOn: $on).flatListRow()
    }
}

private struct OptionUndoRow: View {
    var title: String
    var when: String

    var body: some View {
        HStack(spacing: Spacing.s) {
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                Text(when).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            }
            Spacer(minLength: Spacing.xs)
            Button("Undo", systemImage: "arrow.uturn.backward") {}.labelStyle(.iconOnly).rowButton()
        }
        .padding(.vertical, Spacing.xs)
    }
}

extension View {
    fileprivate func optionCheckAgain(_ phase: OptionScreen.Phase) -> some View {
        toolbar {
            ToolbarItem(placement: .topBarTrailing) { CheckAgainButton(checking: phase == .working) {} }
        }
    }
}

// MARK: - B1, a status board

/// Today's page, tightened: every check on one page with its own light. A row counts up while it reads, then
/// shows how many or a tick. No page has to be opened to find out.
struct OptionB1: View {
    let phase: OptionScreen.Phase

    var body: some View {
        SettingsPage("Library") {
            if phase == .start {
                fixAll.titleRow()
            }
            row("Duplicates", "square.on.square", .duplicates, found: 4, soFar: 2, read: phase.read)
            row("Split albums", "square.split.2x1", .splitAlbums, found: 3, soFar: 3, read: 1)
            row("Mixed quality", "waveform", .mixedQuality, found: 2, soFar: 0, read: phase.read)
            row("Tags and covers", "tag", .tags, found: 5, soFar: 0, read: 0.18)
            OptionAutoFix()
            Section {
                OptionFacts()
            } header: {
                SettingsHeader("1,512 albums")
            }
            Section {
                if phase == .done {
                    OptionUndoRow(title: "Fixed 12 albums", when: "Just now").flatListRow()
                }
                OptionUndoRow(title: "Merged Blonde by Frank Ocean", when: "3 h ago").flatListRow()
            } header: {
                SettingsHeader("Recent changes")
            }
        }
        .optionCheckAgain(phase)
    }

    private var fixAll: some View {
        Button {} label: {
            Text("Fix all 12")
                .font(.plex(.rowTitle, weight: .semibold))
                .foregroundStyle(Color.onBrand)
                .frame(maxWidth: .infinity)
        }
        .buttonStyle(.glassProminent)
        .tint(.brand)
        .controlSize(.large)
        .padding(.vertical, Spacing.xs)
    }

    private func row(_ title: String, _ systemImage: String, _ route: SettingsRoute, found: Int, soFar: Int,
                     read: Double) -> some View {
        NavigationLink(value: route) {
            HStack(spacing: Spacing.s) {
                Image(systemName: systemImage)
                    .font(.glyph(.rowTitle))
                    .foregroundStyle(.inkSecondary)
                    .frame(width: 26)
                Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                Spacer(minLength: Spacing.xs)
                light(found: phase == .working ? soFar : phase == .done ? 0 : found, read: phase == .working ? read : 1)
            }
            .padding(.vertical, Spacing.s)
        }
        .flatListRow()
    }

    @ViewBuilder private func light(found: Int, read: Double) -> some View {
        HStack(spacing: Spacing.xs) {
            if found > 0 {
                Text("\(found)").font(.plex(.rowTitle, weight: .semibold)).monospacedDigit().foregroundStyle(.warning)
            }
            if read < 1 {
                if found == 0 {
                    Text("\(Int(read * 100))%").font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
                }
                OptionRing(progress: read, size: 18)
            } else if found == 0 {
                Image(systemName: "checkmark.circle.fill").font(.glyph(.rowTitle)).foregroundStyle(.statusGood)
            } else {
                Image(systemName: "exclamationmark.circle.fill").font(.glyph(.rowTitle)).foregroundStyle(.warning)
            }
        }
    }
}

// MARK: - B2, the moon and the covers

/// Artwork first: the moon fills as the library is read, and the albums that need something are covers on
/// shelves, one per problem, each with one button. Nothing to open.
struct OptionB2: View {
    let phase: OptionScreen.Phase

    var body: some View {
        SettingsPage("Library") {
            moon.titleRow()
            switch phase {
            case .working:
                shelf("Duplicates", "2", [kidA, untrue], waiting: 2)
                shelf("Split albums", "3", splits, button: "Fix")
                shelf("Tags and covers", nil, [], waiting: 4)
            case .start:
                shelf("Duplicates", "4", [kidA, untrue, punisher, rounds], button: "Fix")
                shelf("Split albums", "3", splits, button: "Fix")
                shelf("Tags and covers", "5", tags, button: "Fix")
                shelf("Mixed quality", "2", mixed, button: "Get")
            case .done:
                shelf("Never played", "214", unplayed)
                shelf("Upgrades", "37", upgrades, button: "Get")
                shelf("Biggest", "612 GB", biggest)
            }
            OptionAutoFix()
        }
        .optionCheckAgain(phase)
    }

    private var moon: some View {
        HStack(spacing: Spacing.l) {
            MoonView(illumination: phase == .working ? phase.read : phase == .done ? 1 : 0.93, size: 92, glow: true)
            VStack(alignment: .leading, spacing: 0) {
                Text(phase == .working ? "640" : phase == .done ? "All good" : "14 to fix")
                    .plexStyle(phase == .working ? .display : .title)
                    .monospacedDigit()
                    .foregroundStyle(.ink)
                Text(phase == .working ? "of 1,512 albums" : "1,512 albums")
                    .font(.plex(.body))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
            }
            Spacer(minLength: Spacing.xs)
            if phase == .start {
                Button {} label: {
                    Text("Fix all").font(.plex(.bodyMedium)).foregroundStyle(Color.onBrand)
                }
                .buttonStyle(.glassProminent)
            }
        }
        .padding(.vertical, Spacing.xs)
    }

    private struct Tile: Identifiable {
        var album: DemoAlbum
        var detail: String
        var id: String { album.title }
    }

    private var kidA: Tile { Tile(album: DemoCatalogue.kidA, detail: "2 copies") }
    private var untrue: Tile { Tile(album: DemoCatalogue.untrue, detail: "2 copies") }
    private var punisher: Tile { Tile(album: DemoCatalogue.punisher, detail: "2 copies") }
    private var rounds: Tile { Tile(album: DemoCatalogue.rounds, detail: "2 songs twice") }
    private var splits: [Tile] {
        [Tile(album: DemoCatalogue.musicHasTheRight, detail: "3 parts"), Tile(album: DemoCatalogue.dragon, detail: "2 parts"),
         Tile(album: DemoCatalogue.desire, detail: "2 parts")]
    }
    private var tags: [Tile] {
        [Tile(album: DemoCatalogue.jubilee, detail: "No cover"), Tile(album: DemoCatalogue.okComputer, detail: "No year"),
         Tile(album: DemoCatalogue.sable, detail: "Small cover"), Tile(album: DemoCatalogue.beTheCowboy, detail: "No year")]
    }
    private var mixed: [Tile] {
        [Tile(album: DemoCatalogue.inRainbows, detail: "2 MP3s"), Tile(album: DemoCatalogue.jubilee, detail: "1 MP3")]
    }
    private var unplayed: [Tile] {
        [Tile(album: DemoCatalogue.sable, detail: "Bon Iver"), Tile(album: DemoCatalogue.jubilee, detail: "Japanese Breakfast"),
         Tile(album: DemoCatalogue.dragon, detail: "Big Thief"), Tile(album: DemoCatalogue.desire, detail: "Caroline Polachek")]
    }
    private var upgrades: [Tile] {
        [Tile(album: DemoCatalogue.rounds, detail: "MP3 320"), Tile(album: DemoCatalogue.beTheCowboy, detail: "MP3 256"),
         Tile(album: DemoCatalogue.untrue, detail: "MP3 320"), Tile(album: DemoCatalogue.kidA, detail: "MP3 320")]
    }
    private var biggest: [Tile] {
        [Tile(album: DemoCatalogue.okComputer, detail: "2.4 GB"), Tile(album: DemoCatalogue.inRainbows, detail: "1.9 GB"),
         Tile(album: DemoCatalogue.musicHasTheRight, detail: "1.7 GB"), Tile(album: DemoCatalogue.punisher, detail: "1.6 GB")]
    }

    private func shelf(_ title: String, _ count: String?, _ tiles: [Tile], button: String? = nil, waiting: Int = 0) -> some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            OptionHeader(title, count: count) {
                if let button { Button(button) {}.rowButton() }
            }
            .padding(.horizontal, Spacing.page)
            ScrollView(.horizontal) {
                HStack(alignment: .top, spacing: Spacing.s) {
                    ForEach(tiles) { tile in OptionTile(album: tile.album, detail: tile.detail) }
                    ForEach(0..<waiting, id: \.self) { _ in
                        SkeletonBlock(width: 104, height: 104, cornerRadius: Radius.xl)
                    }
                }
                .padding(.horizontal, Spacing.page)
            }
            .scrollIndicators(.hidden)
        }
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets())
    }
}

private struct OptionTile: View {
    var album: DemoAlbum
    var detail: String

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.hair) {
            CoverArt(album.cover, size: 104)
                .padding(.bottom, Spacing.xxs)
            Text(album.title).font(.plex(.footnote, weight: .medium)).foregroundStyle(.ink).lineLimit(1)
            Text(detail).font(.plex(.footnote)).foregroundStyle(.inkSecondary).lineLimit(1)
        }
        .frame(width: 104, alignment: .leading)
    }
}

// MARK: - B3, one list to work through

/// Every problem in one list, whichever check found it: the album, what's wrong, its fix. One button does
/// the lot. The list fills while the check runs, and an empty list is the answer.
struct OptionB3: View {
    let phase: OptionScreen.Phase

    private struct Problem: Identifiable {
        var album: DemoAlbum
        var symbol: String
        var what: String
        var fix = "Fix"
        var id: String { album.title + what }
    }

    private static let all: [Problem] = [
        Problem(album: DemoCatalogue.kidA, symbol: "square.on.square", what: "2 copies, 402 MB"),
        Problem(album: DemoCatalogue.musicHasTheRight, symbol: "square.split.2x1", what: "Split in 3"),
        Problem(album: DemoCatalogue.untrue, symbol: "square.on.square", what: "2 copies, 132 MB"),
        Problem(album: DemoCatalogue.jubilee, symbol: "photo", what: "No cover"),
        Problem(album: DemoCatalogue.inRainbows, symbol: "waveform", what: "2 MP3s in FLAC", fix: "Get"),
        Problem(album: DemoCatalogue.dragon, symbol: "square.split.2x1", what: "Split in 2"),
        Problem(album: DemoCatalogue.okComputer, symbol: "tag", what: "No year"),
        Problem(album: DemoCatalogue.punisher, symbol: "square.on.square", what: "2 copies, 331 MB"),
        Problem(album: DemoCatalogue.desire, symbol: "square.split.2x1", what: "Split in 2"),
        Problem(album: DemoCatalogue.sable, symbol: "photo", what: "Small cover"),
    ]

    private var problems: [Problem] {
        switch phase {
        case .working: Array(Self.all.prefix(3))
        case .start: Self.all
        case .done: []
        }
    }

    var body: some View {
        SettingsPage("Library") {
            if phase == .done {
                EmptyState("All good", illumination: 1).titleRow()
                OptionAutoFix()
                OptionFacts()
                Section {
                    OptionUndoRow(title: "Fixed 12 albums", when: "Just now").flatListRow()
                } header: {
                    SettingsHeader("Recent changes")
                }
            } else {
                ForEach(problems) { problem in row(problem).flatListRow() }
                if phase == .working {
                    waiting.titleRow()
                } else {
                    OptionAutoFix()
                    OptionFacts()
                }
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) { bottom }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) { CheckAgainButton(checking: phase == .working) {} }
            if phase == .start {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Button("Duplicates", systemImage: "square.on.square") {}
                        Button("Split albums", systemImage: "square.split.2x1") {}
                    } label: {
                        Image(systemName: "line.3.horizontal.decrease")
                    }
                    .accessibilityLabel("Filter")
                }
            }
        }
    }

    /// More to come, at the rows' own size.
    private var waiting: some View {
        VStack(alignment: .leading, spacing: Spacing.m) {
            ForEach(0..<3, id: \.self) { index in
                HStack(spacing: Spacing.s) {
                    SkeletonBlock(width: CoverSize.row, height: CoverSize.row, cornerRadius: Radius.lg)
                    VStack(alignment: .leading, spacing: Spacing.xs) {
                        SkeletonBlock(width: 150, height: 14)
                        SkeletonBlock(width: 96, height: 11)
                    }
                }
                .opacity(1 - Double(index) * 0.3)
            }
        }
        .padding(.vertical, Spacing.xs)
    }

    private func row(_ problem: Problem) -> some View {
        HStack(spacing: Spacing.s) {
            CoverArt(problem.album.cover, size: CoverSize.row)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(problem.album.title).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                HStack(spacing: Spacing.xxs) {
                    Image(systemName: problem.symbol).font(.glyph(.footnote)).foregroundStyle(.warning)
                    Text(problem.what).font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary).lineLimit(1)
                }
            }
            Spacer(minLength: Spacing.xs)
            Button(problem.fix) {}.rowButton()
        }
        .padding(.vertical, Spacing.xs)
    }

    @ViewBuilder private var bottom: some View {
        switch phase {
        case .start:
            StickyActionButton(title: "Fix all 12", systemImage: "checkmark.circle") {}
                .foregroundStyle(Color.onBrand)
                .padding(.horizontal, Spacing.page)
                .padding(.bottom, Spacing.xs)
                .bottomScrim()
        case .working:
            HStack(spacing: Spacing.s) {
                OptionRing(progress: phase.read, size: 24)
                Text("640 of 1,512").font(.plex(.rowTitle)).monospacedDigit().foregroundStyle(.ink)
            }
            .padding(.horizontal, Spacing.l)
            .frame(height: 52)
            .glassEffect(.regular, in: .capsule)
            .padding(.bottom, Spacing.xs)
        case .done:
            EmptyView()
        }
    }
}
