import SwiftUI

/// The library at a glance, in type rather than tiles: one big number with a line of facts under
/// it, then ranked lists and two small column charts (spec C6).
struct StatsView: View {
    @Environment(AppModel.self) private var app
    @State private var stats: LibraryStats?
    @State private var problem: APIError?
    @State private var counting = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageTitle("Your library")
                if let problem, stats == nil {
                    ErrorState(problem) { Task { await load(fresh: false) } }
                } else if let stats {
                    LibraryHeadline(stats: stats)
                        .padding(.top, Spacing.l)
                    totals(stats)
                    sections(stats)
                } else {
                    LoadingState()
                }
            }
            .padding(.horizontal, Spacing.page)
            .padding(.bottom, 80)
        }
        .nightSky()
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if let stats {
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        Task { await load(fresh: true) }
                    } label: {
                        Image(systemName: "arrow.clockwise")
                            .symbolEffect(.rotate, isActive: counting)
                    }
                    .disabled(counting)
                    .accessibilityLabel("Count again, counted \(SearchFormat.ago(stats.computedAt))")
                }
            }
        }
        .refreshable { await load(fresh: true) }
        .task { await load(fresh: false) }
        .onTopic(["downloads"]) { await load(fresh: false) }
    }

    private func load(fresh: Bool) async {
        counting = fresh
        defer { counting = false }
        do {
            let found = try await app.api { try await $0.libraryStats(fresh: fresh) }
            withAnimation(.smooth) {
                stats = found
                problem = nil
            }
            if fresh { Haptics.success() }
        } catch {
            if APIError.from(error).isCancelled { return }
            problem = APIError.from(error)
        }
    }

    /// The other totals as one line of facts under the number, as Apple Music does under an album
    /// title, so the number stays the one thing that leads.
    private func totals(_ stats: LibraryStats) -> some View {
        Text(StatsView.facts(stats))
            .font(.plex(.detail))
            .monospacedDigit()
            .foregroundStyle(.inkSecondary)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.top, Spacing.s)
    }

    /// "611 artists, 15,902 songs, 51 days of music, 712 GB".
    nonisolated static func facts(_ stats: LibraryStats) -> String {
        let n = { (count: Int, one: String) in "\(SearchFormat.count(count)) \(count == 1 ? one : one + "s")" }
        return [n(stats.artists, "artist"), n(stats.songs, "song"), "\(SearchFormat.listening(stats.seconds)) of music",
                Format.bytes(stats.bytes)].joined(separator: ", ")
    }

    // MARK: Sections

    @ViewBuilder
    private func sections(_ stats: LibraryStats) -> some View {
        let qualityTotal = max(1, stats.qualities.reduce(0) { $0 + $1.count })
        StatSection("Sound quality") {
            ForEach(stats.qualities, id: \.label) { share in
                StatLine(label: share.label, value: "\(SearchFormat.count(share.count)) \(share.count == 1 ? "song" : "songs")",
                         detail: "\(Int((Double(share.count) / Double(qualityTotal) * 100).rounded()))%",
                         labelColor: StatsTier.color(share.tier))
            }
        }
        if !stats.topArtists.isEmpty {
            StatSection("Most albums") {
                ForEach(Array(stats.topArtists.prefix(8).enumerated()), id: \.element.label) { i, share in
                    NavigationLink(value: SearchRoute.artist(share.label)) {
                        RankedLine(rank: i + 1, label: share.label, value: Format.plural(share.count, "album"))
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        if !stats.decades.isEmpty {
            StatSection("By decade") {
                ColumnChart(shares: stats.decades) { $0 }
            }
        }
        if !stats.genres.isEmpty {
            StatSection("Genres") {
                ForEach(Array(stats.genres.prefix(8).enumerated()), id: \.element.label) { i, share in
                    RankedLine(rank: i + 1, label: share.label, value: "\(SearchFormat.count(share.count)) \(share.count == 1 ? "song" : "songs")")
                }
            }
        }
        if let imports = stats.imports, imports.contains(where: { $0.count > 0 }) {
            let total = imports.reduce(0) { $0 + $1.count }
            StatSection("Added through delune", note: Format.plural(total, "album")) {
                ColumnChart(shares: imports) { StatsView.monthLabel($0) }
            }
        }
        if let importers = stats.importers, importers.count > 1 {
            StatSection("Who added the most") {
                ForEach(Array(importers.prefix(6).enumerated()), id: \.element.label) { i, share in
                    RankedLine(rank: i + 1, label: share.label.capitalized, value: Format.plural(share.count, "album"))
                }
            }
        }
        if app.canSoulseek, let peers = stats.topPeers, !peers.isEmpty {
            StatSection("Downloaded most from") {
                ForEach(Array(peers.prefix(6).enumerated()), id: \.element.label) { i, share in
                    RankedLine(rank: i + 1, label: share.label, value: "\(SearchFormat.count(share.count)) \(share.count == 1 ? "file" : "files")")
                }
            }
        }
    }

    /// "2026-09" → "Sep".
    nonisolated static func monthLabel(_ label: String) -> String {
        let parts = label.split(separator: "-")
        guard parts.count == 2, let month = Int(parts[1]), (1...12).contains(month) else { return label }
        return ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][month - 1]
    }
}

/// A titled block of the stats page: a header, then flat lines. No card around it.
private struct StatSection<Content: View>: View {
    let title: String
    var note: String?
    @ViewBuilder var content: Content

    init(_ title: String, note: String? = nil, @ViewBuilder content: () -> Content) {
        self.title = title
        self.note = note
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline) {
                Text(title)
                    .plexStyle(.section)
                    .foregroundStyle(.ink)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                if let note {
                    Text(note)
                        .font(.plex(.detail))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                }
            }
            .padding(.bottom, Spacing.xs)
            content
        }
        .padding(.top, Spacing.section)
    }
}

/// "Lossless   11,480 songs, 72%": the label in its colour.
private struct StatLine: View {
    let label: String
    let value: String
    var detail: String?
    var labelColor: Color = .ink

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(label)
                .font(.plex(size: 17, weight: .medium, relativeTo: .body))
                .foregroundStyle(labelColor)
            Spacer()
            Text([value, detail].compactMap { $0 }.joined(separator: ", "))
                .font(.plex(.detail))
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
        }
        .padding(.vertical, 9)
        .overlay(alignment: .bottom) { Rectangle().fill(.hairline).frame(height: 1) }
    }
}

/// A ranked line: a big quiet number, the name, the count.
private struct RankedLine: View {
    let rank: Int
    let label: String
    let value: String

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.s) {
            Text("\(rank)")
                .font(.plex(size: 22, weight: .bold, relativeTo: .title3))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
                .frame(width: 30, alignment: .leading)
            Text(label)
                .font(.plex(size: 17, weight: .medium, relativeTo: .body))
                .foregroundStyle(.ink)
                .lineLimit(1)
            Spacer(minLength: Spacing.xs)
            Text(value)
                .font(.plex(.detail))
                .monospacedDigit()
                .foregroundStyle(.inkSecondary)
        }
        .padding(.vertical, 9)
        .overlay(alignment: .bottom) { Rectangle().fill(.hairline).frame(height: 1) }
        .contentShape(Rectangle())
    }
}

/// Vertical bars, the count over each and the label under it.
private struct ColumnChart: View {
    let shares: [StatShare]
    let label: (String) -> String

    var body: some View {
        let top = max(1, shares.map(\.count).max() ?? 1)
        HStack(alignment: .bottom, spacing: 6) {
            ForEach(shares, id: \.label) { share in
                VStack(spacing: 4) {
                    Text(SearchFormat.count(share.count))
                        .font(.plex(size: 11, weight: .regular, relativeTo: .caption2))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                    UnevenRoundedRectangle(topLeadingRadius: 6, topTrailingRadius: 6)
                        .fill(Color.brand.opacity(share.count == top ? 0.95 : 0.6))
                        .frame(maxWidth: 40)
                        .frame(height: max(4, 140 * CGFloat(share.count) / CGFloat(top)))
                    Text(label(share.label))
                        .font(.plex(size: 11, weight: .regular, relativeTo: .caption2))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                }
                .frame(maxWidth: .infinity)
            }
        }
        .frame(height: 190, alignment: .bottom)
        .padding(.top, Spacing.s)
        .accessibilityElement(children: .combine)
    }
}
