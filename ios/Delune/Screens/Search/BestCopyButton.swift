import SwiftUI

/// "Get best copy": delune finds the best complete copy of an album, downloads it, checks every
/// track and tries someone else's copy when one fails. Once it's going, this says where it's got
/// to (web: best-copy.tsx). The button and its status morph into each other on glass. When
/// Soulseek has nothing (`soulseekEmpty`, or the hunt waits with nothing to pick), "Fetch with
/// <downloader>" leads for people who may use the server's outside downloader. At most one reason
/// line under it, in plain words.
struct BestCopyButton: View {
    let artist: String
    let album: String
    var year: Int? = nil
    var cover: String? = nil
    var prominent = true
    /// The search finished and nobody shares it.
    var soulseekEmpty = false
    /// Fetch with shows here when it leads. A page whose ⋯ has it already (the song's) says false.
    var fetchInline = true
    /// The line under it for a start that didn't go. A page with a status line of its own says false.
    var showsReason = true
    /// The library album the copy goes into, when it has part of it.
    var joins: TargetAlbum? = nil

    @Environment(AppModel.self) private var app
    @State private var quality: MinQuality = .lossless
    @State private var repeatDownload: RepeatDownload?
    @Namespace private var glass

    /// Fetch with is the main button here.
    private var fetchLeads: Bool {
        let hunt = app.hunts.hunt(artist: artist, album: album)
        return fetchInline && app.getting.fetchWith != nil && GetAbilities.canFetch(hunt)
            && GetAbilities.fetchLeads(hunt, soulseekEmpty: soulseekEmpty)
    }

    /// Why the last tap didn't go, in plain words: a start the server refused, or a hand-over to
    /// the downloader it turned down. The hunt's own status says the rest.
    private func reason(_ hunt: Hunt?) -> String? {
        guard showsReason, let hunt else { return nil }
        if hunt.didntStart { return PlainReason.line(hunt.message) ?? "Didn't start" }
        return hunt.reason.flatMap { PlainReason.line($0, downloader: hunt.fallbackMissed) }
    }

    var body: some View {
        let getting = app.getting
        if getting.hunt, !artist.isEmpty, !album.isEmpty {
            VStack(alignment: .leading, spacing: Spacing.xs) {
                GlassEffectContainer(spacing: Spacing.xs) {
                    if let hunt = app.hunts.hunt(artist: artist, album: album) {
                        HuntStatusButton(hunt: hunt)
                            .glassEffectID("hunt", in: glass)
                    } else {
                        HStack(spacing: Spacing.xs) {
                            startButton
                                .glassEffectID("hunt", in: glass)
                            qualityMenu
                                .glassEffectID("quality", in: glass)
                        }
                    }
                }
                .animation(.smooth, value: app.hunts.hunt(artist: artist, album: album)?.status)
                if let hunt = app.hunts.hunt(artist: artist, album: album), let reason = reason(hunt) {
                    // Try again only when it could go now; a refusal says why and stops there.
                    ReasonLine(reason: reason, retry: hunt.didntStart ? retry(hunt) : nil)
                }
                if fetchLeads {
                    FetchWithButton(artist: artist, album: album, year: year, cover: cover)
                }
            }
            .animation(.smooth, value: fetchLeads)
            .repeatDownloadConfirm($repeatDownload)
        } else if getting.ask, !artist.isEmpty, !album.isEmpty {
            AskForItButton(artist: artist, album: album, cover: cover)
        }
    }

    @ViewBuilder
    private var startButton: some View {
        let label = HStack(spacing: Spacing.xs) {
            Image(systemName: "arrow.down.to.line")
            Text("Get best copy")
        }
        .font(.plex(.rowTitle, weight: .semibold))
        .frame(maxWidth: .infinity)
        // Fetch with takes the lead when Soulseek has nothing: one primary button.
        if prominent, !fetchLeads {
            Button(action: start) { label }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
        } else {
            Button(action: start) { label.foregroundStyle(.ink) }
                .buttonStyle(.glass)
                .controlSize(.large)
        }
    }

    private var qualityMenu: some View {
        Menu {
            Picker("Lowest quality", selection: $quality) {
                ForEach(MinQuality.allCases.filter { $0 != .any }) { Text($0.label).tag($0) }
            }
        } label: {
            HStack(spacing: Spacing.xxs) {
                Text(quality.shortLabel)
                Image(systemName: "chevron.up.chevron.down").font(.glyph(.caption, weight: .semibold))
            }
            .font(.plex(.bodyMedium))
            .foregroundStyle(.ink)
        }
        .buttonStyle(.glass)
        .controlSize(.large)
        .fixedSize()
        .accessibilityLabel("Lowest quality")
        .accessibilityValue(quality.label)
    }

    private func start() { start(again: false) }

    /// Try again for a start that failed for a reason trying again could fix; none for a refusal.
    private func retry(_ hunt: Hunt) -> (() -> Void)? {
        guard Starts.shared.isTransient(hunt.id) else { return nil }
        return { Task { try? await app.hunts.retry(hunt) } }
    }

    /// Shows as starting at once (the hunt's placeholder takes the button's place). The server
    /// says 409 `in-library` when the library already has every track at this quality or better:
    /// the placeholder goes, and this asks, then goes again with `again`. Any other refusal stays
    /// on the placeholder, with its reason under it.
    private func start(again: Bool) {
        var request = HuntRequest(artist: artist, album: album, year: year, cover: cover, minQuality: quality)
        request.again = again
        // Got again: the copy goes into the library's album, not beside it.
        request.targetAlbum = joins ?? (again ? TargetAlbum(artist: artist, album: album) : nil)
        Task {
            do {
                _ = try await app.hunts.start(request)
            } catch let error as APIError where error.code == "in-library" && !again {
                let holding = await app.holding(artist: artist, album: album, context: nil)
                repeatDownload = RepeatDownload(album: album, fact: LibraryCopy.fact(holding)) { start(again: true) }
            } catch {
                // Shown on the placeholder.
            }
        }
    }
}

/// "Fetch with <downloader>": the server's outside downloader gets the album now, through its
/// hunt (`HuntsModel.fetchWith`), so the status above says where it is and the result waits in
/// Review. Only for people who may use it. A refusal shows once, under `BestCopyButton`.
struct FetchWithButton: View {
    let artist: String
    let album: String
    var year: Int? = nil
    var cover: String? = nil

    @Environment(AppModel.self) private var app

    var body: some View {
        let hunt = app.hunts.hunt(artist: artist, album: album)
        if let name = app.getting.fetchWith, GetAbilities.canFetch(hunt) {
            Button {
                app.hunts.fetchWith(artist: artist, album: album, year: year, cover: cover)
            } label: {
                Label(GetAbilities.fetchTitle(name, hunt: hunt), systemImage: "square.and.arrow.down")
                    .font(.plex(.rowTitle, weight: .semibold))
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.glassProminent)
            .controlSize(.large)
        }
    }
}

/// Fetch with, under ⋯, where it isn't the page's main button: "Try <name> again" once it missed.
struct FetchWithMenuItem: View {
    let artist: String
    let album: String
    var year: Int? = nil
    var cover: String? = nil
    /// "Fetch the album with <name>", on a page that can also fetch one song.
    var namesAlbum = false
    /// The library album it goes into, when it has part of it.
    var joins: TargetAlbum? = nil

    @Environment(AppModel.self) private var app

    var body: some View {
        let hunt = app.hunts.hunt(artist: artist, album: album)
        if let name = app.getting.fetchWith, !artist.isEmpty, GetAbilities.canFetch(hunt) {
            Button {
                app.hunts.fetchWith(artist: artist, album: album, year: year, cover: cover, joins: joins)
            } label: {
                let title = GetAbilities.fetchTitle(name, hunt: hunt)
                Label(namesAlbum && title.hasPrefix("Fetch with") ? "Fetch the album with \(name)" : title,
                      systemImage: "square.and.arrow.down")
            }
        }
    }
}

/// For people who can ask but not download: files a request for the album, and says "Asked" once
/// it's in, which pushes Requests where they are. An admin's approval gets the best copy. The one
/// way to ask, everywhere: a copy's page sends that copy and its note along.
struct AskForItButton: View {
    let artist: String
    let album: String
    var cover: String? = nil
    /// One person's copy, when asked for from its page.
    var download: DownloadJobRequest? = nil
    var qualityLabel: String? = nil
    var note: String? = nil
    /// On a card: the card's size of button (Explore, New releases). Nil for a page's full width.
    var size: CardButtonSize? = nil
    /// The server already says it's asked for (an Explore pick's state).
    var alreadyAsked = false

    @Environment(AppModel.self) private var app
    @State private var sending = false
    @State private var sent = false
    @State private var problem: APIError?

    /// Asked already, here or anywhere else, and not turned down.
    private var asked: Bool {
        sent || alreadyAsked || RequestsModel.shared.requests.contains {
            $0.requestedBy == app.me?.username && $0.status != .declined
                && $0.title.caseInsensitiveCompare(album) == .orderedSame
                && ($0.artist ?? "").caseInsensitiveCompare(artist) == .orderedSame
        }
    }

    var body: some View {
        if let size {
            card(size)
        } else {
            page
        }
    }

    /// A card's button: Ask for it, then Asked, which pushes Requests where you are.
    private func card(_ size: CardButtonSize) -> some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            if asked {
                NavigationLink {
                    RequestsView()
                } label: {
                    HStack(spacing: Spacing.xs) {
                        Image(systemName: "checkmark").font(.glyph(.footnote, weight: .bold)).frame(width: 18, height: 18)
                        Text("Asked").foregroundStyle(.inkSecondary).lineLimit(1)
                    }
                    .font(size.font)
                    .frame(maxWidth: size.fills ? .infinity : nil)
                    .padding(.horizontal, size.fills ? 0 : Spacing.xs)
                    .padding(.vertical, size.fills ? 0 : Spacing.xxs)
                }
                .buttonStyle(.glass)
                .controlSize(size.control)
            } else {
                CardStartButton(size: size, title: "Ask for it", systemImage: "hand.raised", starting: sending,
                                startingTitle: "Ask for it", action: ask)
            }
            if let problem {
                ReasonLine(error: problem) { ask() }
            }
        }
        .animation(.smooth, value: asked)
    }

    private var page: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            if asked {
                NavigationLink {
                    RequestsView()
                } label: {
                    HStack(spacing: Spacing.s) {
                        Image(systemName: "checkmark").font(.glyph(.footnote, weight: .bold))
                        Text("Asked").font(.plex(.bodyMedium)).foregroundStyle(.inkSecondary)
                        Spacer(minLength: 0)
                        Image(systemName: "chevron.right")
                            .font(.glyph(.caption, weight: .semibold))
                            .foregroundStyle(.inkTertiary)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .buttonStyle(.glass)
                .controlSize(.large)
            } else {
                Button(action: ask) {
                    HStack(spacing: Spacing.xs) {
                        if sending { StartingMark(size: 16) } else { Image(systemName: "hand.raised") }
                        Text("Ask for it")
                    }
                    .font(.plex(.rowTitle, weight: .semibold))
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
                .disabled(sending)
            }
            if let problem {
                ReasonLine(error: problem) { ask() }
            }
        }
        .animation(.smooth, value: asked)
    }

    private func ask() {
        sending = true
        problem = nil
        let request = NewRequest(title: album, artist: artist, query: "\(artist) \(album)", link: nil, download: download,
                                 qualityLabel: qualityLabel, note: note.flatMap { $0.isEmpty ? nil : String($0.prefix(500)) },
                                 cover: cover)
        Task {
            defer { sending = false }
            do {
                try await app.api { try await $0.createRequest(request) }
                sent = true
                Haptics.success()
                // The moment notifications obviously help: they say when it's approved and added.
                Task { await PushManager.shared.askAfterFirstDownload() }
                await RequestsModel.shared.refresh()
            } catch {
                problem = APIError.from(error)
                Haptics.error()
            }
        }
    }
}

/// A hunt under way, where the "Get best copy" button was. While it's busy, or when there's
/// nothing to choose, the button itself is the status (a ring filling with the download and
/// "5 of 12"), and a tap opens its ⋯ in place: no sheet for something that's only information
/// (Apple Music's download button). A choice or a problem opens the hunt's sheet over this page,
/// sized to what's in it, or pushes it when this page is in a sheet already (`huntSheet`); a hunt
/// ready for someone who imports opens its review.
struct HuntStatusButton: View {
    let hunt: Hunt
    @Environment(AppModel.self) private var app
    @State private var showing: Hunt?

    private var job: DownloadJob? { hunt.downloadId.flatMap { app.downloads.job(id: $0) } }
    private var plan: HuntSheetPlan {
        HuntSheetPlan(hunt: hunt, me: app.me, fetchWith: app.getting.fetchWith, integrations: app.getting.integrations, job: job)
    }

    var body: some View {
        let plan = plan
        Group {
            if hunt.isPlaceholder {
                label(plan, trailing: nil)
                    .modifier(StatusButtonShape())
            } else {
                switch plan.open {
                case .inPlace:
                    if plan.menu.isEmpty {
                        label(plan, trailing: nil)
                            .modifier(StatusButtonShape())
                    } else {
                        Menu {
                            HuntMenuItems(items: plan.menu, run: run)
                        } label: {
                            label(plan, trailing: nil)
                        }
                        .menuStyle(.button)
                        .buttonStyle(.glass)
                        .controlSize(.large)
                    }
                case .review(let id):
                    Button { Router.shared.openReview(id) } label: { label(plan, trailing: "chevron.right") }
                        .buttonStyle(.glass)
                        .controlSize(.large)
                case .sheet:
                    Button { showing = hunt } label: { label(plan, trailing: "chevron.up") }
                        .buttonStyle(.glass)
                        .controlSize(.large)
                }
            }
        }
        .huntSheet($showing)
    }

    /// The mark, the state, and how far it's got or where a tap goes.
    private func label(_ plan: HuntSheetPlan, trailing symbol: String?) -> some View {
        HStack(spacing: Spacing.s) {
            HuntStatusIcon(hunt: hunt, progress: hunt.status == .downloading ? job?.progress : nil)
            Text(hunt.label(for: app.me))
                .font(.plex(.bodyMedium))
                .foregroundStyle(hunt.labelColor(for: app.me))
                .lineLimit(1)
            Spacer(minLength: 0)
            if case .progress(let progress?) = plan.look {
                Text(progress.count)
                    .font(.plex(.detail, weight: .medium))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
                    .contentTransition(.numericText())
            } else if let symbol {
                Image(systemName: symbol)
                    .font(.glyph(.caption, weight: .semibold))
                    .foregroundStyle(.inkTertiary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// ⋯ in place: the same actions as the sheet's, without the sheet.
    private func run(_ item: HuntSheetPlan.MenuItem) {
        let hunt = hunt
        switch item {
        case .searchAgain:
            Task { try? await app.hunts.retry(hunt) }
        case .fetch, .fetchAgain:
            Haptics.impact()
            app.hunts.fetchWith(artist: hunt.artist, album: hunt.album, year: hunt.year, cover: hunt.cover)
        case .fetchWithIntegration(let service):
            Haptics.impact()
            let provider = service.provider
            Task { try? await app.hunts.fetchWithIntegration(hunt, provider: provider) }
        case .findOnSoulseek:
            Router.shared.push(.find("\(hunt.artist) \(hunt.album)"))
        case .getLossy, .openAlbum:
            showing = hunt
        case .notNow:
            Task { try? await app.hunts.declineFree(hunt) }
        case .stop:
            app.hunts.stopWithUndo(hunt)
        }
    }
}

/// A status that isn't a button looks like one that is: the same glass capsule, at the same size.
private struct StatusButtonShape: ViewModifier {
    func body(content: Content) -> some View {
        content
            .font(.plex(.bodyMedium))
            .padding(.horizontal, Spacing.m)
            .frame(minHeight: 50)
            .glassEffect(.regular, in: .capsule)
    }
}

/// A small ring while a hunt is busy (filling with the download), otherwise a mark for where it stopped.
struct HuntStatusIcon: View {
    let hunt: Hunt
    var progress: Double? = nil

    var body: some View {
        if hunt.isPlaceholder, !hunt.didntStart {
            StartingMark(size: 18)
        } else if hunt.didntStart {
            Image(systemName: StatusLook.failedSymbol)
                .font(.glyph(.body, weight: .semibold))
                .foregroundStyle(.danger)
        } else if let progress {
            FillRing(progress: progress, tint: .ink)
        } else if hunt.isBusy {
            InlineSpinner(.small, tint: .statusBusy)
        } else {
            Image(systemName: symbol)
                .font(.glyph(.body, weight: .semibold))
                .foregroundStyle(hunt.labelColor)
        }
    }

    private var symbol: String {
        switch hunt.status {
        case .review, .done: "checkmark.circle.fill"
        case .needsPick: "hand.point.up.left"
        case .watching: "clock"
        case .cancelled: "stop.circle"
        default: "circle.dotted"
        }
    }
}

extension Hunt {
    var labelColor: Color {
        switch status {
        case .review, .done: .qualityLossless
        case .needsPick: .warning
        default: .ink
        }
    }

    /// Quiet for a pick someone else makes for you.
    func labelColor(for me: Me?) -> Color {
        status == .needsPick && !Hunt.mayPickCopies(me) ? .ink : labelColor
    }
}

/// One song handed to the server's outside downloader: the song's own link (the server makes it from
/// the Deezer id), never its album's, so a song isn't searched for as an album. What it gets waits in
/// Review; a refusal or a miss says why in plain words.
@MainActor
enum SongFetch {
    /// Starts it; the job, or nil with the reason shown as a toast.
    @discardableResult
    /// `joins`: the library album that lacks it.
    static func start(
        _ app: AppModel, deezerId: Int64, title: String, artist: String?, joins: TargetAlbum? = nil
    ) async -> DownloadJob? {
        do {
            let job = try await app.api {
                try await $0.fetchTrack(deezerId: deezerId, title: title, artist: artist, joins: joins)
            }
            Haptics.success()
            await app.downloads.refresh()
            return job
        } catch {
            Haptics.error()
            let message = APIError.message(error)
            Toasts.shared.error(PlainReason.line(message) ?? message)
            return nil
        }
    }
}
