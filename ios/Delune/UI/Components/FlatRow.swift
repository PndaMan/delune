import SwiftUI

/// A flat native row: optional leading art, a title, a detail line (and an optional note under
/// it), optional trailing content.
/// No card, no chevron; hairline separators come from the list.
///
///     FlatRow("Punisher", detail: "Phoebe Bridgers") { CoverArt(cover, size: CoverSize.row) }
struct FlatRow<Leading: View, Trailing: View>: View {
    var title: String
    var detail: String?
    var detailStyle: Color = .inkSecondary
    /// A third line, e.g. a status under the artist.
    var note: String?
    var noteStyle: Color = .inkSecondary
    /// Unread or otherwise needing attention: the title gets heavier.
    var emphasised = false
    @ViewBuilder var leading: Leading
    @ViewBuilder var trailing: Trailing

    init(
        _ title: String, detail: String? = nil, detailStyle: Color = .inkSecondary, note: String? = nil,
        noteStyle: Color = .inkSecondary, emphasised: Bool = false,
        @ViewBuilder leading: () -> Leading = { EmptyView() }, @ViewBuilder trailing: () -> Trailing = { EmptyView() }
    ) {
        self.title = title
        self.detail = detail
        self.detailStyle = detailStyle
        self.note = note
        self.noteStyle = noteStyle
        self.emphasised = emphasised
        self.leading = leading()
        self.trailing = trailing()
    }

    var body: some View {
        HStack(spacing: Spacing.s) {
            leading
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(title)
                    .font(.plex(emphasised ? .headline : .rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                if let detail {
                    Text(detail)
                        .font(.plex(.detail))
                        .foregroundStyle(detailStyle)
                        .lineLimit(1)
                }
                if let note {
                    Text(note)
                        .font(.plex(.footnote))
                        .foregroundStyle(noteStyle)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: Spacing.xs)
            trailing
        }
        .padding(.vertical, Spacing.s)
        .contentShape(Rectangle())
    }
}

/// People in rows: one avatar size for every list of people (Messages, Contacts).
enum AvatarSize {
    static let row: CGFloat = 44
}

extension View {
    /// A button at the end of a row (Unblock, Unhide, Review, Connect): small glass, detail type.
    /// `prominent` only for the screen's one main action.
    @ViewBuilder
    func rowButton(prominent: Bool = false) -> some View {
        let sized = font(.plex(.detail, weight: .semibold)).controlSize(.small)
        if prominent {
            sized.buttonStyle(.glassProminent)
        } else {
            sized.buttonStyle(.glass)
        }
    }

    /// A row in a `List` on the night sky: no background, hairline separators, page margins.
    func flatListRow() -> some View {
        listRowBackground(Color.clear)
            .listRowSeparatorTint(.hairline)
            .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
    }

    /// A plain list on the night sky.
    func flatList() -> some View {
        listStyle(.plain)
            .nightSky()
    }
}

#Preview {
    List {
        FlatRow("Punisher", detail: "Phoebe Bridgers") {
            CoverArt(DemoCatalogue.punisher.cover, size: CoverSize.row)
        } trailing: {
            QualityMark(label: "FLAC", tier: .lossless)
        }
        .flatListRow()
        FlatRow("OK Computer", detail: "Radiohead", note: "Track 6 of 12 from vinylghost", emphasised: true) {
            CoverArt(DemoCatalogue.okComputer.cover, size: CoverSize.row, progress: 0.46)
        } trailing: {
            Text("2.4 MB/s").font(.plex(.footnote)).monospacedDigit().foregroundStyle(.inkSecondary)
        }
        .flatListRow()
        FlatRow("Weekly digest").flatListRow()
    }
    .flatList()
    .environment(AppModel.shared)
}
