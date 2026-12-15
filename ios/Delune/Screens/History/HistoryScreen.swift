import SwiftUI

/// Everything downloaded and requested, newest first (placeholder for spec B §3). A sheet from
/// the avatar menu.
struct HistoryScreen: View {
    @Environment(AppModel.self) private var app
    @State private var requests: [MusicRequest] = []
    @State private var loaded = false

    private struct Entry: Identifiable {
        var id: String
        var title: String
        var artist: String?
        var what: String
        var tone: Color
        var at: Int64
        var folder: (artist: String?, album: String)?
    }

    private var entries: [Entry] {
        let jobs = app.downloads.jobs.map { job in
            Entry(
                id: job.id, title: Format.albumName(job.title), artist: job.parent, what: what(job), tone: tone(job),
                at: job.importedAt ?? job.createdAt, folder: (job.parent, job.title))
        }
        let asked = requests.map { request in
            Entry(
                id: request.id, title: request.title, artist: request.artist, what: what(request), tone: tone(request),
                at: request.requestedAt, folder: nil)
        }
        return (jobs + asked).sorted { $0.at > $1.at }
    }

    var body: some View {
        NavigationStack {
            List {
                if entries.isEmpty {
                    if loaded {
                        EmptyState("Nothing here yet").flatListRow().listRowSeparator(.hidden)
                    } else {
                        LoadingState().flatListRow().listRowSeparator(.hidden)
                    }
                }
                ForEach(entries) { entry in
                    FlatRow(entry.title, detail: entry.artist, note: entry.what, noteStyle: entry.tone) {
                        if let folder = entry.folder {
                            CoverArt.folder(artist: folder.artist, album: folder.album, size: CoverSize.small)
                        } else {
                            CoverArt(nil, size: CoverSize.small)
                        }
                    } trailing: {
                        Text(Format.relative(entry.at)).font(.plex(.footnote)).foregroundStyle(.inkTertiary)
                    }
                    .flatListRow()
                }
            }
            .listStyle(.plain)
            .nightSky()
            .navigationTitle("History")
            .navigationBarTitleDisplayMode(.inline)
        }
        .task {
            requests = (try? await app.api { try await $0.requests() }) ?? []
            loaded = true
        }
    }

    private func what(_ job: DownloadJob) -> String {
        switch job.status {
        case .imported: "Added to the library"
        case .failed: "Download failed"
        case .cancelled: "Download stopped"
        case .ready: "Waiting in review"
        default: "Downloading"
        }
    }

    private func tone(_ job: DownloadJob) -> Color {
        switch job.status {
        case .imported: .statusGood
        case .failed, .cancelled: .danger
        default: .inkSecondary
        }
    }

    private func what(_ request: MusicRequest) -> String {
        let who = request.requestedBy.capitalized
        switch request.status {
        case .pending: return "\(who) asked for it"
        case .declined: return request.reason.map { "Declined: \($0)" } ?? "Declined"
        case .available: return "\(who)'s request is in the library"
        case .failed: return "\(who)'s request didn't work out"
        default: return "\(who)'s request is on the way"
        }
    }

    private func tone(_ request: MusicRequest) -> Color {
        switch request.status {
        case .available: .statusGood
        case .declined, .failed: .danger
        default: .inkSecondary
        }
    }
}

#Preview {
    HistoryScreen().environment(AppModel.shared)
}
