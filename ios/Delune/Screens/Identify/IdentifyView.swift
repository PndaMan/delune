import SwiftUI
import UIKit

/// Identify, over everything: listening (a pulsing orb, like Shazam), then the song on its album's
/// cover with a way to get the album. Opened from Search's home, the Control Center control, the
/// Lock Screen widget and Siri (`delune://open/identify`), or with a past result from Search.
struct IdentifyView: View {
    @State private var model: IdentifyModel
    @Environment(\.dismiss) private var dismiss

    init(request: IdentifyRequest) {
        _model = State(initialValue: IdentifyModel(start: request.start))
    }

    var body: some View {
        NavigationStack {
            content
                .toolbar {
                    if model.phase != .listening {
                        ToolbarItem(placement: .topBarLeading) { SheetCloseButton() }
                    }
                    if model.song != nil {
                        ToolbarItem(placement: .topBarTrailing) {
                            Button { model.listen() } label: {
                                Image(systemName: "waveform")
                                    .foregroundStyle(.brand)
                            }
                            .accessibilityLabel("Identify again")
                        }
                    }
                }
                .navigationBarTitleDisplayMode(.inline)
                // The result's own links leave the cover for Search (`IdentifiedScreen.open`); a
                // hunt opened from Get best copy still pushes here.
                .searchDestinations()
        }
        .task { model.begin() }
        .onDisappear { model.cancel() }
        .animation(.smooth(duration: 0.45), value: model.phase)
    }

    @ViewBuilder
    private var content: some View {
        switch model.phase {
        case .listening:
            ListeningScreen { dismiss() }
                .transition(.opacity)
        case .found(let song):
            IdentifiedScreen(song: song, model: model)
                .transition(.opacity.combined(with: .scale(scale: 0.96)))
        case .noMatch:
            IdentifyStopped(symbol: "waveform", title: "No match", action: "Try again") { model.listen() }
        case .failed(let problem, let code):
            if problem == .microphone {
                IdentifyStopped(symbol: "mic.slash", title: problem.message, action: "Open Settings") {
                    if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                }
            } else {
                IdentifyStopped(symbol: "exclamationmark.circle", title: problem.message, code: code, action: "Try again") {
                    model.listen()
                }
            }
        }
    }
}

// MARK: - Listening

/// The orb, its rings and one word. Cancel is the only control.
private struct ListeningScreen: View {
    let cancel: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            Spacer()
            ListeningOrb()
            Text("Listening")
                .plexStyle(.title)
                .foregroundStyle(.ink)
                .padding(.top, Spacing.section)
            Spacer()
            Spacer()
            Button(action: cancel) {
                Text("Cancel")
                    .font(.plex(.rowTitle, weight: .semibold))
                    .foregroundStyle(.ink)
                    .padding(.horizontal, Spacing.l)
                    .padding(.vertical, Spacing.xxs)
            }
            .buttonStyle(.glass)
            .controlSize(.large)
            .padding(.bottom, Spacing.xl)
        }
        .frame(maxWidth: .infinity)
        .background {
            ZStack {
                Color.ground
                RadialGradient(colors: [Color.brand.opacity(0.35), .clear], center: UnitPoint(x: 0.5, y: 0.42),
                               startRadius: 0, endRadius: 320)
            }
            .ignoresSafeArea()
        }
        .toolbar(.hidden, for: .navigationBar)
    }
}

/// A brand disc that breathes, with rings rippling out of it. Still rings with Reduce Motion.
struct ListeningOrb: View {
    var size: CGFloat = 150
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            TimelineView(.animation(paused: reduceMotion)) { context in
                let t = context.date.timeIntervalSinceReferenceDate
                ZStack {
                    ForEach(0..<3, id: \.self) { ring in
                        let phase = reduceMotion ? 0.25 + Double(ring) * 0.2
                            : ((t + Double(ring) * 0.8).truncatingRemainder(dividingBy: 2.4)) / 2.4
                        Circle()
                            .stroke(Color.brand.opacity(0.5), lineWidth: 2)
                            .frame(width: size + 20, height: size + 20)
                            .scaleEffect(0.7 + 1.2 * phase)
                            .opacity(reduceMotion ? 0.4 : 1 - phase)
                    }
                    Circle()
                        .fill(Color.brand)
                        .frame(width: size, height: size)
                        .shadow(color: Color.brand.opacity(0.45), radius: 30, y: 20)
                        .scaleEffect(reduceMotion ? 1 : 1 + 0.025 * sin(t * 2 * .pi / 1.2))
                }
            }
            Image(systemName: "waveform")
                .font(.system(size: size * 0.41, weight: .semibold)) // type-scale: fixed
                .foregroundStyle(.onBrand)
                .symbolEffect(.variableColor.iterative.reversing, options: .repeating, isActive: !reduceMotion)
        }
        .frame(width: size + 20, height: size + 20)
        .accessibilityElement()
        .accessibilityLabel("Listening")
    }
}

// MARK: - Found

/// The song on its album's cover, then the album's one action. The album, the artist and Find
/// close the cover and open in Search, so closing never loses the page you went to (Shazam hands
/// off to Apple Music the same way).
private struct IdentifiedScreen: View {
    let song: IdentifiedSong
    let model: IdentifyModel

    @Environment(AppModel.self) private var app

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                coverLink
                    .frame(maxWidth: 300)
                    .padding(.horizontal, Spacing.xxl)
                    .padding(.top, Spacing.s)
                Text(song.title)
                    .font(.plex(.title, weight: .bold))
                    .tracking(-0.7)
                    .foregroundStyle(.ink)
                    .multilineTextAlignment(.center)
                    .lineLimit(3)
                    .minimumScaleFactor(0.75)
                    .padding(.top, Spacing.xl)
                if !song.artist.isEmpty {
                    artistLink
                        .padding(.top, Spacing.hair)
                }
                if let line = song.albumLine {
                    Text(line)
                        .font(.plex(.detail))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                        .multilineTextAlignment(.center)
                        .padding(.top, Spacing.xs)
                }
                if model.inLibrary {
                    Label(model.album?.inLibrary?.qualityLabel.map { "In your library as \($0)" } ?? "In your library",
                          systemImage: "checkmark.circle")
                        .font(.plex(.detail))
                        .foregroundStyle(.qualityLossless)
                        .padding(.top, Spacing.s)
                        .transition(.opacity)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, Spacing.page)
            .padding(.bottom, Spacing.xl)
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize)
        .background { AlbumGlow(cover: song.cover, artist: song.artist, album: song.album) }
        .nightSky()
        .safeAreaInset(edge: .bottom, spacing: 0) {
            actions
                .padding(.horizontal, Spacing.page)
                .padding(.top, Spacing.s)
                .padding(.bottom, Spacing.xs)
                .bottomScrim()
        }
        .animation(.smooth, value: model.inLibrary)
        .animation(.smooth, value: model.resolving)
    }

    private var hit: AlbumHit? { song.albumHit }

    @ViewBuilder
    private var coverLink: some View {
        let cover = CoverArt.album(song.cover, artist: song.artist, album: song.album ?? song.title, cornerRadius: Radius.xxl,
                                   state: song.album.flatMap { app.coverState(artist: song.artist, album: $0, inLibrary: model.inLibrary) })
            .shadow(color: .black.opacity(0.55), radius: 30, y: 18)
        if let hit {
            Button { open(.album(hit)) } label: { cover }
                .buttonStyle(.plain)
                .accessibilityLabel("\(hit.title), open album")
        } else {
            cover
        }
    }

    private var artistLink: some View {
        Button { open(.artist(song.artist)) } label: {
            Text(song.artist)
                .font(.plex(.headline, weight: .regular))
                .foregroundStyle(.inkSecondary)
                .lineLimit(1)
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder
    private var actions: some View {
        HStack(alignment: .top, spacing: Spacing.xs) {
            if model.resolving {
                // The button, waiting, in its own place.
                Capsule()
                    .fill(Color.washMuted)
                    .frame(maxWidth: .infinity, minHeight: 50, maxHeight: 50)
                    .skeletonPulse()
                    .accessibilityLabel("Finding the album")
            } else if let hit, model.inLibrary {
                Button { open(.album(hit)) } label: {
                    Label("Open album", systemImage: "square.stack")
                        .font(.plex(.rowTitle, weight: .semibold))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Spacing.xxs)
                }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
            } else if let hit, app.canHunt || app.canRequest {
                // Get best copy, or Ask for it for people who may only ask.
                BestCopyButton(artist: hit.artist, album: hit.title, year: hit.year, cover: hit.cover)
            } else if app.canSearch {
                Button { open(.find(hit.map { "\($0.artist) \($0.title)" } ?? song.searchQuery)) } label: {
                    Label("Find on Soulseek", systemImage: "magnifyingglass")
                        .font(.plex(.rowTitle, weight: .semibold))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Spacing.xxs)
                }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
            }
        }
    }

    /// Closes the cover and opens the page in Search, over its home.
    private func open(_ route: SearchRoute) {
        Router.shared.openInSearch(route)
    }
}

// MARK: - Stopped

/// No match, or something in the way: a quiet disc, what happened, and the one thing to do.
private struct IdentifyStopped: View {
    let symbol: String
    let title: String
    /// The error behind it, small, for a bug report: "SHError 202".
    var code: String? = nil
    let action: String
    let perform: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            Spacer()
            ZStack {
                Circle().fill(Color.washMuted)
                Image(systemName: symbol)
                    .font(.glyph(.hero, weight: .semibold))
                    .imageScale(.large)
                    .foregroundStyle(.inkTertiary)
            }
            .frame(width: 150, height: 150)
            Text(title)
                .plexStyle(.title)
                .foregroundStyle(.ink)
                .multilineTextAlignment(.center)
                .padding(.top, Spacing.section)
                .padding(.horizontal, Spacing.page)
            if let code {
                Text(code)
                    .plexStyle(.caption)
                    .monospacedDigit()
                    .foregroundStyle(.inkTertiary)
                    .textSelection(.enabled)
                    .padding(.top, Spacing.xs)
                    .padding(.horizontal, Spacing.page)
            }
            Spacer()
            Spacer()
            StickyActionButton(title: action, action: perform)
                .padding(.horizontal, Spacing.page)
                .padding(.bottom, Spacing.xs)
        }
        .frame(maxWidth: .infinity)
        .nightSky()
    }
}
