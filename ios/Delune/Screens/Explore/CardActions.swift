import SwiftUI

/// How big a card's one button is: filling a card in a row, or on its own beside a big cover.
enum CardButtonSize: Sendable {
    case compact, regular

    var font: Font {
        switch self {
        case .compact: .plex(.detail, weight: .semibold)
        case .regular: .plex(.rowTitle, weight: .semibold)
        }
    }

    var control: ControlSize { self == .compact ? .regular : .large }
    var fills: Bool { self == .compact }
}

/// A card's button once something's under way: its icon and where it's got to, in plain glass.
struct CardStatusButton<Icon: View>: View {
    var size: CardButtonSize = .compact
    let text: String
    var color: Color = .ink
    @ViewBuilder var icon: Icon
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: Spacing.xs) {
                icon.frame(width: 18, height: 18)
                Text(text).foregroundStyle(color).lineLimit(1)
            }
            .font(size.font)
            .frame(maxWidth: size.fills ? .infinity : nil)
            .padding(.horizontal, size.fills ? 0 : Spacing.xs)
            .padding(.vertical, size.fills ? 0 : Spacing.xxs)
        }
        .buttonStyle(.glass)
        .controlSize(size.control)
    }
}

/// A card's one action before it's tapped, prominent: Get best copy or Ask for it.
struct CardStartButton: View {
    var size: CardButtonSize = .compact
    let title: String
    let systemImage: String
    var starting = false
    /// What it says while it's on its way.
    var startingTitle = "Looking"
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: Spacing.xs) {
                if starting {
                    StartingMark(size: size == .compact ? 13 : 16)
                } else {
                    Image(systemName: systemImage).font(.glyph(size == .compact ? .caption : .body, weight: .bold))
                }
                Text(starting ? startingTitle : title).lineLimit(1)
            }
            .font(size.font)
            .frame(maxWidth: size.fills ? .infinity : nil)
            .padding(.horizontal, size.fills ? 0 : Spacing.xs)
            .padding(.vertical, size.fills ? 0 : Spacing.xxs)
        }
        .buttonStyle(.glassProminent)
        .controlSize(size.control)
        .disabled(starting)
    }
}

/// Get best copy on a card for any album (a followed artist's new release): it turns into the
/// hunt's status, which opens the hunt's sheet where you are. The 409 `in-library` asks first,
/// as on the album page.
struct CardGetButton: View {
    let artist: String
    let album: String
    var year: Int? = nil
    var cover: String? = nil

    @Environment(AppModel.self) private var app
    @State private var repeatDownload: RepeatDownload?

    private var hunt: Hunt? { app.hunts.hunt(artist: artist, album: album) }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            if let hunt {
                CardStatusButton(text: hunt.shortLabel(for: app.me), color: hunt.labelColor(for: app.me)) {
                    HuntStatusIcon(hunt: hunt)
                } action: {
                    HuntSheets.shared.show(hunt)
                }
                if hunt.didntStart {
                    ReasonLine(reason: hunt.message ?? "Didn't start")
                }
            } else {
                CardStartButton(title: "Get best copy", systemImage: "arrow.down.to.line") { start(again: false) }
            }
        }
        .animation(.smooth, value: hunt?.status)
        .repeatDownloadConfirm($repeatDownload)
    }

    private func start(again: Bool) {
        var request = HuntRequest(artist: artist, album: album, year: year, cover: cover, minQuality: .lossless)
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
