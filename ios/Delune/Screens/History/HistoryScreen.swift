import SwiftUI

/// Everything downloaded and requested, newest first (web: /history, spec B §3). A sheet from the
/// avatar menu and the Downloads title.
struct HistoryScreen: View {
    enum Filter: String, CaseIterable, Identifiable {
        case everything = "All"
        case added = "Added"
        case requests = "Requests"
        case problems = "Failed"
        var id: String { rawValue }
    }

    enum Tone { case good, bad, warn, plain }

    struct Entry: Identifiable {
        var id: String
        var title: String
        var artist: String?
        var what: String
        var tone: Tone
        var at: Int64
        var who: String?
        var isRequest: Bool
        var query: String
        var folder: (artist: String?, album: String)?
        /// The cover the server sent, when it did (requests do).
        var cover: String? = nil
    }

    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var filter: Filter = .everything
    /// nil: everyone. Defaults to you.
    @State private var person: String?? = .none

    private var requests: RequestsModel { RequestsModel.shared }
    private var me: String? { app.me?.username }

    private var everyone: [String] {
        let names = Set(app.downloads.jobs.compactMap(\.requestedBy) + requests.requests.map(\.requestedBy))
        return names.sorted()
    }

    /// Whose history: you unless you've picked someone (or everyone).
    private var whose: String? {
        switch person {
        case .none: me
        case .some(let chosen): chosen
        }
    }

    private var entries: [Entry] {
        let jobs = app.downloads.jobs.map { job in
            let (what, tone) = describe(job)
            return Entry(
                id: job.id, title: Format.albumName(job.title), artist: job.parent, what: what, tone: tone,
                at: job.importedAt ?? job.createdAt,
                // `username` is the Soulseek peer it came from, not a person here: a job nobody
                // asked for is the downloader's own.
                who: job.requestedBy, isRequest: false,
                query: "\(job.parent ?? "") \(Format.albumName(job.title))", folder: (job.parent, job.title))
        }
        let asked = requests.requests.map { request in
            let (what, tone) = describe(request)
            return Entry(
                id: request.id, title: request.title, artist: request.artist, what: what, tone: tone,
                at: request.requestedAt, who: request.requestedBy, isRequest: true, query: request.query,
                folder: (request.artist, request.title), cover: request.cover)
        }
        return (jobs + asked)
            .filter { entry in
                switch filter {
                case .everything: true
                case .added: entry.what.hasPrefix("Added")
                case .requests: entry.isRequest
                case .problems: entry.tone == .bad || entry.tone == .warn || entry.what == "Stopped"
                }
            }
            .filter { entry in
                guard app.canApprove, let whose else { return true }
                // Jobs you started have no requester; they're yours.
                return (entry.who ?? me) == whose
            }
            .sorted { $0.at > $1.at }
    }

    var body: some View {
        NavigationStack {
            List {
                PageTitle("History") { if app.canApprove, everyone.count > 1 { personMenu } }.titleRow()
                Picker("Show", selection: $filter) {
                    ForEach(Filter.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .titleRow()
                .padding(.bottom, Spacing.xs)

                let shown = entries
                if shown.isEmpty {
                    Group {
                        if app.downloads.loaded || requests.loaded {
                            EmptyState("Nothing here yet", illumination: 0.2, actionTitle: "Find an album") {
                                router.go(.tab(.search))
                            }
                        } else if let error = app.loadFailure(app.downloads.error ?? requests.error) {
                            ErrorState(error) {
                                Task {
                                    async let downloads: Void = app.downloads.refresh()
                                    async let others: Void = requests.refresh()
                                    _ = await (downloads, others)
                                }
                            }
                        } else {
                            LoadingState()
                        }
                    }
                    .titleRow()
                }
                ForEach(shown) { entry in
                    row(entry)
                        .flatListRow()
                        .contextMenu {
                            Button { router.search(entry.query) } label: {
                                Label("Search for it", systemImage: "magnifyingglass")
                            }
                        }
                }
            }
            .listStyle(.plain)
            .nightSky()
            .animation(.smooth, value: filter)
            .navigationTitle("History")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
                    .sharedBackgroundVisibility(.hidden)
            }
        }
        // A sheet, so no pull to refresh: it loads when it opens, and live updates do the rest.
        .task {
            async let jobs: Void = app.downloads.refresh()
            async let asked: Void = requests.refresh()
            _ = await (jobs, asked)
        }
    }

    private var personMenu: some View {
        Menu {
            Picker("Whose history", selection: Binding(get: { whose }, set: { person = .some($0) })) {
                Text("Everyone").tag(String?.none)
                ForEach(everyone, id: \.self) { name in
                    Text(name == me ? "You" : name.firstName).tag(String?.some(name))
                }
            }
        } label: {
            HStack(spacing: Spacing.xxs) {
                Text(whose.map { $0 == me ? "You" : $0.firstName } ?? "Everyone")
                Image(systemName: "chevron.up.chevron.down").font(.glyph(.caption, weight: .semibold))
            }
            .font(.plex(.bodyMedium))
        }
        .buttonStyle(.glass)
    }

    private func row(_ entry: Entry) -> some View {
        HStack(spacing: Spacing.s) {
            if let folder = entry.folder {
                CoverArt.album(entry.cover, artist: folder.artist, album: folder.album, size: CoverSize.row)
            }
            VStack(alignment: .leading, spacing: Spacing.hair) {
                // The album, then its artist and what happened in the outcome's colour: two lines, as on the web.
                Text(entry.title)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text("\(entry.artist ?? "Unknown artist"), \(Text(whatLine(entry)).foregroundStyle(color(entry.tone)))")
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            Text(Date(timeIntervalSince1970: TimeInterval(entry.at)).formatted(.dateTime.day().month(.abbreviated)))
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
        }
        .padding(.vertical, Spacing.xs)
    }

    private func whatLine(_ entry: Entry) -> String {
        // Lower case after the artist's comma: "Burial, added".
        let what = entry.what.prefix(1).lowercased() + entry.what.dropFirst()
        guard whose == nil, let who = entry.who, who != me else { return what }
        return "\(what), for \(who.firstName)"
    }

    private func color(_ tone: Tone) -> Color {
        switch tone {
        case .good: .statusGood
        case .bad: .danger
        case .warn: .warning
        case .plain: .inkSecondary
        }
    }

    private func describe(_ job: DownloadJob) -> (String, Tone) {
        switch job.status {
        case .imported:
            return ("Added", .good)
        case .failed: return ("Failed", .bad)
        case .cancelled: return ("Stopped", .plain)
        case .ready: return ("In review", .plain)
        default: return ("Downloading", .plain)
        }
    }

    private func describe(_ request: MusicRequest) -> (String, Tone) {
        let reason = request.reason.map { ", \($0)" } ?? ""
        let tone: Tone = switch request.status {
        case .available: .good
        // Declined needs a new plan (orange); only a failure is red, as on the web.
        case .declined: .warn
        case .failed: .bad
        default: .plain
        }
        return ("\(request.statusLabel)\(reason)", tone)
    }
}

#Preview {
    HistoryScreen().environment(AppModel.shared).environment(Router.shared)
}
