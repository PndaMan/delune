import SwiftUI

extension StatusTone {
    var color: Color {
        switch self {
        case .quiet, .busy: .inkSecondary
        case .good: .statusGood
        case .warning: .warning
        case .danger: .danger
        }
    }
}

/// A status in the app's one look (`StatusLook`), for a sheet or a page: the mark and the state,
/// a bar under it while something is under way, and at most one line of detail. A failure is a red
/// triangle and one sentence; progress is a bar with "5 of 12"; done is a green check.
struct StatusBlock: View {
    let look: StatusLook
    let title: String
    var detail: String? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
                mark
                Text(title)
                    .font(.plex(.rowTitle, weight: .semibold))
                    .foregroundStyle(look.isProgress ? Color.ink : look.tone.color)
                    .lineLimit(3)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: Spacing.xs)
                if case .progress(let progress?) = look {
                    Text(progress.count)
                        .font(.plex(.detail, weight: .medium))
                        .monospacedDigit()
                        .foregroundStyle(.inkSecondary)
                        .contentTransition(.numericText())
                }
            }
            if case .progress(let progress?) = look {
                ProgressView(value: progress.fraction)
                    .progressViewStyle(.linear)
                    .tint(.brand)
                    .animation(.smooth, value: progress.fraction)
                    .accessibilityLabel(title)
                    .accessibilityValue(progress.count)
            }
            if let detail, !detail.isEmpty {
                Text(detail)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder
    private var mark: some View {
        switch look {
        case .progress(let progress):
            if progress == nil {
                InlineSpinner(.mini, tint: .inkSecondary)
                    .alignmentGuide(.firstTextBaseline) { $0[.bottom] - 3 }
            }
        default:
            if let symbol = look.symbol {
                Image(systemName: symbol)
                    .font(.glyph(.body, weight: .semibold))
                    .foregroundStyle(look.tone.color)
                    .symbolRenderingMode(.hierarchical)
            }
        }
    }
}

/// The header of a status sheet or page: a small cover, the album in headline type, and its artist.
/// Sized for a sheet that's only as tall as what's in it, not a page title.
struct StatusHeader<Cover: View>: View {
    let title: String
    let subtitle: String?
    @ViewBuilder var cover: Cover

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.s) {
            cover
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(title)
                    .plexStyle(.headline)
                    .foregroundStyle(.ink)
                    .lineLimit(2)
                    .accessibilityAddTraits(.isHeader)
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.plex(.detail))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 0)
        }
    }
}

#Preview {
    VStack(spacing: Spacing.l) {
        StatusBlock(look: .progress(StatusProgress(done: 5, total: 12, fraction: 0.46)), title: "Downloading",
                    detail: "From vinylghost")
        StatusBlock(look: .progress(nil), title: "Waiting", detail: "Number 3 in line")
        StatusBlock(look: .failed, title: "Soulseek isn't connected")
        StatusBlock(look: .attention(symbol: StatusLook.failedSymbol), title: "Not found", detail: "SpotiFLAC couldn't find it")
        StatusBlock(look: .good(symbol: "checkmark.circle.fill"), title: "Ready for review")
    }
    .padding()
    .nightSky()
}
