import SwiftUI

/// What can be done with a pasted Bandcamp or SoundCloud link beyond Soulseek: buy it or fetch
/// what you bought, take a free download, or run the server's own program for the link
/// (web: BandcampOfferLine, soundcloud TrackActions, FetchWithCommand).
struct ResolvedLinkActions: View {
    let link: ResolvedLink
    let url: String
    /// The search finished and nobody shares it.
    let nothingFound: Bool

    @Environment(AppModel.self) private var app

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            if link.provider == "bandcamp", let artist = link.artist, let album = Self.album(of: link) {
                BandcampOfferButton(artist: artist, album: album)
            }
            if Self.isSoundcloud(link.provider), link.kind == "track" {
                SoundcloudTrackActions(url: url)
            }
            if nothingFound, !link.isPlaylist, app.canSettings {
                FetchWithCommandButton(url: url, title: link.album ?? link.title, artist: link.artist)
            }
        }
    }

    /// The album a link is about: the album itself, or the one a track is on.
    static func album(of link: ResolvedLink) -> String? {
        switch link.kind {
        case "album": link.title
        case "track": link.album
        default: nil
        }
    }

    static func isSoundcloud(_ provider: String) -> Bool {
        provider == "sound-cloud" || provider == "soundcloud"
    }
}

/// Bought on Bandcamp: fetch the files. Not bought: buy it there. Nothing when it isn't on Bandcamp.
struct BandcampOfferButton: View {
    let artist: String
    let album: String

    @Environment(AppModel.self) private var app
    @State private var offer: BandcampOffer?
    @State private var working = false
    @State private var startedID: String?
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            if let offer {
                if offer.owned, let purchase = offer.purchase {
                    if let startedID, let status = app.downloads.fetchStatus(startedID).label(going: "Downloading") {
                        // It went: a status where the button was, here, not another tab.
                        Label(status, systemImage: "checkmark")
                            .foregroundStyle(.ink)
                            .padding(.horizontal, Spacing.m)
                            .padding(.vertical, Spacing.xs)
                            .glassEffect(.regular, in: .capsule)
                    } else if app.canDownload {
                        Button { get(purchase) } label: {
                            HStack(spacing: Spacing.xs) {
                                if working { InlineSpinner(.small) } else { Image(systemName: "arrow.down.to.line") }
                                Text("Get the files from Bandcamp")
                            }
                            .foregroundStyle(.ink)
                        }
                        .buttonStyle(.glass)
                        .disabled(working)
                    }
                } else if let address = URL(string: offer.url) {
                    Link(destination: address) {
                        HStack(spacing: Spacing.xs) {
                            Image(systemName: "cart")
                            Text(BandcampPrice.text(offer).map { "Buy on Bandcamp, \($0)" } ?? "Buy on Bandcamp")
                        }
                        .foregroundStyle(.ink)
                    }
                    .buttonStyle(.glass)
                }
            }
            if let error {
                Text(error)
                    .font(.plex(.footnote))
                    .foregroundStyle(.danger)
            }
        }
        .font(.plex(.bodyMedium))
        .task(id: "\(artist)|\(album)") {
            let (artist, album) = (artist, album)
            let found = try? await app.api { try await $0.bandcampOffer(artist: artist, album: album) }
            withAnimation(.smooth) { offer = found }
        }
    }

    private func get(_ purchase: String) {
        working = true
        error = nil
        Task {
            defer { working = false }
            do {
                let job = try await app.api { try await $0.downloadPurchase(purchase) }
                withAnimation(.smooth) { startedID = job.id }
                Haptics.success()
            } catch {
                self.error = error.localizedDescription
                Haptics.error()
            }
        }
    }
}

/// A SoundCloud track: its free download when the artist gives one, and the track itself.
struct SoundcloudTrackActions: View {
    let url: String

    @Environment(AppModel.self) private var app
    @State private var detail: SoundcloudTrackDetail?
    @State private var source: ExternalSource?
    @State private var working = false
    @State private var startedID: String?
    @State private var error: String?

    /// Where its fetch is, once started here; nil brings the button back.
    private var status: String? {
        startedID.flatMap { app.downloads.fetchStatus($0).label(going: "Fetching for review") }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            HStack(spacing: Spacing.xs) {
                if let free = detail?.freeDownload {
                    if fetchable(free) {
                        Button { fetch(free) } label: {
                            HStack(spacing: Spacing.xs) {
                                if working {
                                    InlineSpinner(.small)
                                } else {
                                    Image(systemName: status == nil ? "arrow.down.to.line" : "checkmark")
                                }
                                Text(status ?? "Free download")
                            }
                            .foregroundStyle(.ink)
                        }
                        .buttonStyle(.glass)
                        .disabled(working || status != nil)
                    } else if let address = URL(string: free) {
                        Link(destination: address) {
                            Label("Free download", systemImage: "arrow.down.to.line")
                                .foregroundStyle(.ink)
                        }
                        .buttonStyle(.glass)
                    }
                }
                if let address = URL(string: detail?.url ?? url) {
                    Link(destination: address) {
                        Label("Listen", systemImage: "arrow.up.right")
                            .foregroundStyle(.ink)
                    }
                    .buttonStyle(.glass)
                }
            }
            if let error {
                Text(error)
                    .font(.plex(.footnote))
                    .foregroundStyle(.danger)
            }
        }
        .font(.plex(.bodyMedium))
        .task(id: url) {
            let url = url
            let found = try? await app.api { try await $0.soundcloudTrack(url: url) }
            var program: ExternalSource?
            if app.canSettings {
                program = try? await app.api { try await $0.externalSource() }
            }
            withAnimation(.smooth) {
                detail = found
                source = program
            }
        }
    }

    /// SoundCloud's own download button can be fetched by the server's program; other free
    /// downloads sit behind the artist's own page.
    private func fetchable(_ free: String) -> Bool {
        free == detail?.url && (source?.ready ?? false)
    }

    private func fetch(_ free: String) {
        working = true
        error = nil
        let (title, artist) = (detail?.title ?? "", detail?.artist)
        Task {
            defer { working = false }
            do {
                let job = try await app.api { try await $0.fetchWithCommand(url: free, title: title, artist: artist) }
                withAnimation(.smooth) { startedID = job.id }
                Haptics.success()
            } catch {
                self.error = error.localizedDescription
                Haptics.error()
            }
        }
    }
}

/// Nobody on Soulseek has it and there's no album to hunt for (an album's Fetch with goes through
/// its hunt, `FetchWithButton`): fetch the link with the program the server runs for links. Whether
/// it's fetching comes from the download itself, so coming back never offers it twice.
struct FetchWithCommandButton: View {
    let url: String
    let title: String
    let artist: String?

    @Environment(AppModel.self) private var app
    @State private var source: ExternalSource?
    @State private var working = false
    @State private var startedID: String?
    @State private var error: String?

    /// Where the downloader's job for this link is; nil when there's none, or it can go again.
    private func status(_ source: ExternalSource) -> String? {
        let going = "Fetching with \(source.displayName)"
        // Just started: the list hasn't heard of it yet.
        if let startedID, app.downloads.job(id: startedID) == nil { return going }
        return app.downloads.jobs
            .filter { $0.id == startedID || ($0.username == source.displayName && $0.title == title) }
            .compactMap { FetchStatus($0).label(going: going) }.first
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            if let source, source.ready {
                if let status = status(source) {
                    Label(status, systemImage: "checkmark")
                        .foregroundStyle(.ink)
                        .padding(.horizontal, Spacing.m)
                        .padding(.vertical, Spacing.xs)
                        .glassEffect(.regular, in: .capsule)
                } else {
                    Button(action: fetch) {
                        HStack(spacing: Spacing.xs) {
                            if working { InlineSpinner(.small) } else { Image(systemName: "arrow.down.to.line") }
                            Text("Fetch with \(source.displayName)")
                        }
                        .foregroundStyle(.ink)
                    }
                    .buttonStyle(.glass)
                    .disabled(working)
                }
            }
            if let error {
                Text(error)
                    .font(.plex(.footnote))
                    .foregroundStyle(.danger)
            }
        }
        .font(.plex(.bodyMedium))
        .task {
            let found = try? await app.api { try await $0.externalSource() }
            withAnimation(.smooth) { source = found }
        }
    }

    private func fetch() {
        working = true
        error = nil
        let (url, title, artist) = (url, title, artist)
        Task {
            defer { working = false }
            do {
                let job = try await app.api { try await $0.fetchWithCommand(url: url, title: title, artist: artist) }
                withAnimation(.smooth) { startedID = job.id }
                Haptics.success()
                await app.downloads.refresh()
            } catch {
                self.error = error.localizedDescription
                Haptics.error()
            }
        }
    }
}
