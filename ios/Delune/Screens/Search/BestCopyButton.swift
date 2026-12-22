import SwiftUI

/// "Get best copy": delune finds the best complete copy of an album, downloads it, checks every
/// track and tries someone else's copy when one fails. Once it's going, this says where it's got
/// to (web: best-copy.tsx). The button and its status morph into each other on glass.
struct BestCopyButton: View {
    let artist: String
    let album: String
    var year: Int? = nil
    var cover: String? = nil
    var prominent = true

    @Environment(AppModel.self) private var app
    @State private var quality: MinQuality = .lossless
    @State private var repeatDownload: RepeatDownload?
    @Namespace private var glass

    var body: some View {
        if app.canHunt, !artist.isEmpty, !album.isEmpty {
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
                if let hunt = app.hunts.hunt(artist: artist, album: album), hunt.didntStart {
                    ReasonLine(reason: hunt.message ?? "Didn't start") {
                        Task { try? await app.hunts.retry(hunt) }
                    }
                }
            }
            .repeatDownloadConfirm($repeatDownload)
        } else if app.canRequest, !artist.isEmpty, !album.isEmpty {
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
        if prominent {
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

    /// Shows as starting at once (the hunt's placeholder takes the button's place). The server
    /// says 409 `in-library` when the library already has every track at this quality or better:
    /// the placeholder goes, and this asks, then goes again with `again`. Any other refusal stays
    /// on the placeholder, with its reason under it.
    private func start(again: Bool) {
        var request = HuntRequest(artist: artist, album: album, year: year, cover: cover, minQuality: quality)
        request.again = again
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

/// For people who can ask but not download: files a request for the album, as Explore's "Ask for
/// it" does, and says "Asked" once it's in (it opens Downloads, where their requests are). An admin's
/// approval gets the best copy.
struct AskForItButton: View {
    let artist: String
    let album: String
    var cover: String? = nil

    @Environment(AppModel.self) private var app
    @State private var sending = false
    @State private var sent = false
    @State private var problem: String?

    /// Asked already, here or anywhere else, and not turned down.
    private var asked: Bool {
        sent || RequestsModel.shared.requests.contains {
            $0.requestedBy == app.me?.username && $0.status != .declined
                && $0.title.caseInsensitiveCompare(album) == .orderedSame
                && ($0.artist ?? "").caseInsensitiveCompare(artist) == .orderedSame
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            if asked {
                Button {
                    Router.shared.go(.tab(.downloads))
                } label: {
                    HStack(spacing: Spacing.s) {
                        Image(systemName: "checkmark").font(.glyph(.footnote, weight: .bold))
                        Text("Asked").font(.plex(.bodyMedium)).foregroundStyle(.inkSecondary)
                        Spacer(minLength: 0)
                        Image(systemName: "arrow.right")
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
                ReasonLine(reason: problem) { ask() }
            }
        }
        .animation(.smooth, value: asked)
    }

    private func ask() {
        sending = true
        problem = nil
        let request = NewRequest(title: album, artist: artist, query: "\(artist) \(album)", link: nil, download: nil,
                                 qualityLabel: nil, note: nil, cover: cover)
        Task {
            defer { sending = false }
            do {
                try await app.api { try await $0.createRequest(request) }
                sent = true
                Haptics.success()
                await RequestsModel.shared.refresh()
            } catch {
                problem = APIError.message(error)
                Haptics.error()
            }
        }
    }
}

/// A hunt under way, where the "Get best copy" button was. Opens Downloads (or Review once it's ready).
struct HuntStatusButton: View {
    let hunt: Hunt
    @Environment(AppModel.self) private var app

    private var job: DownloadJob? { hunt.downloadId.flatMap { app.downloads.job(id: $0) } }

    var body: some View {
        Button {
            Router.shared.go(hunt.status == .review ? .review : .tab(.downloads))
        } label: {
            HStack(spacing: Spacing.s) {
                HuntStatusIcon(hunt: hunt, progress: hunt.status == .downloading ? job?.progress : nil)
                Text(hunt.label)
                    .font(.plex(.bodyMedium))
                    .foregroundStyle(hunt.labelColor)
                    .lineLimit(1)
                Spacer(minLength: 0)
                Image(systemName: "arrow.right")
                    .font(.glyph(.caption, weight: .semibold))
                    .foregroundStyle(.inkTertiary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .buttonStyle(.glass)
        .controlSize(.large)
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
            Image(systemName: "exclamationmark.circle.fill")
                .font(.glyph(.body, weight: .semibold))
                .foregroundStyle(.danger)
        } else if let progress {
            ZStack {
                Circle().stroke(Color.ink.opacity(0.15), lineWidth: 2.5)
                Circle()
                    .trim(from: 0, to: max(0.03, progress))
                    .stroke(Color.ink, style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                    .animation(.smooth, value: progress)
            }
            .frame(width: 18, height: 18)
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
