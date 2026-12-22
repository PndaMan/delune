import SwiftUI

// Placeholders in the final layout, shown the moment a screen opens instead of a spinner
// (docs/ui-rounds/round-9/feedback.md; web: components/ui/skeleton.tsx). Each has the shape of the
// thing it stands in for, so nothing jumps when the data lands: a list row, a cover tile, a sheet
// header. They breathe gently and hold still under Reduce Motion. VoiceOver hears one "Loading".
//
//     if model.loading { SkeletonRows() } else { List { ... } }
//     SkeletonHeader()            // Album, Release, Review before their data
//     SkeletonTiles(count: 4)     // a grid or shelf of covers
//
// Spinners (`InlineSpinner`) are only for the control that's waiting: a button while its call runs.

/// One block of placeholder, in the washed surface colour.
struct SkeletonBlock: View {
    var width: CGFloat? = nil
    var height: CGFloat
    var cornerRadius: CGFloat = Radius.sm

    var body: some View {
        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
            .fill(Color.washMuted)
            .frame(width: width, height: height)
    }
}

/// A list row: art, a title and a detail line, at the height of the real row (56 with art).
struct SkeletonRow: View {
    enum Art { case cover, avatar, number, none }

    var art: Art = .cover
    /// How wide the title is, so a column of them reads as text, not bars.
    var titleWidth: CGFloat = 160

    var body: some View {
        HStack(spacing: Spacing.inline) {
            switch art {
            case .cover: SkeletonBlock(width: 44, height: 44, cornerRadius: Radius.md)
            case .avatar: Circle().fill(Color.washMuted).frame(width: 44, height: 44)
            case .number: SkeletonBlock(width: 20, height: 14)
            case .none: EmptyView()
            }
            VStack(alignment: .leading, spacing: Spacing.xs) {
                SkeletonBlock(width: titleWidth, height: 14)
                if art == .cover || art == .avatar {
                    SkeletonBlock(width: 90, height: 11)
                }
            }
            Spacer(minLength: 0)
        }
        .frame(minHeight: art == .cover || art == .avatar ? 56 : 44)
        .padding(.vertical, Spacing.xxs)
    }
}

/// A column of rows that fades out, so a short list doesn't read as six empty results.
struct SkeletonRows: View {
    var count = 6
    var art: SkeletonRow.Art = .cover
    /// Off inside a `List` row, which has the page margin already (`flatListRow`).
    var inset = true

    var body: some View {
        VStack(spacing: 0) {
            ForEach(0..<count, id: \.self) { index in
                SkeletonRow(art: art, titleWidth: 130 + CGFloat((index * 37) % 90))
                    .opacity(1 - Double(index) / Double(count) * 0.7)
            }
        }
        .padding(.horizontal, inset ? Spacing.page : 0)
        .skeletonPulse()
    }
}

/// Cover tiles in a two-column grid: square art, a title and a year.
struct SkeletonTiles: View {
    var count = 4
    var round = false

    var body: some View {
        LazyVGrid(columns: [GridItem(.flexible(), spacing: Spacing.m), GridItem(.flexible(), spacing: Spacing.m)],
                  spacing: Spacing.xl) {
            ForEach(0..<count, id: \.self) { _ in
                VStack(alignment: .leading, spacing: Spacing.xs) {
                    Group {
                        if round {
                            Circle().fill(Color.washMuted)
                        } else {
                            RoundedRectangle(cornerRadius: Radius.xl, style: .continuous).fill(Color.washMuted)
                        }
                    }
                    .aspectRatio(1, contentMode: .fit)
                    SkeletonBlock(width: 110, height: 14)
                    SkeletonBlock(width: 44, height: 11)
                }
            }
        }
        .padding(.horizontal, Spacing.page)
        .skeletonPulse()
    }
}

/// The top of Album, Release and Review: the big cover, the title block and the one action.
struct SkeletonHeader: View {
    var body: some View {
        VStack(spacing: Spacing.group) {
            RoundedRectangle(cornerRadius: Radius.xxl, style: .continuous)
                .fill(Color.washMuted)
                .frame(width: 240, height: 240)
            VStack(spacing: Spacing.xs) {
                SkeletonBlock(width: 200, height: 22)
                SkeletonBlock(width: 120, height: 14)
            }
            SkeletonBlock(width: 160, height: 50, cornerRadius: 25)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, Spacing.page)
        .skeletonPulse()
    }
}

/// A slow breath (1.2 s), off under Reduce Motion; one "Loading" for VoiceOver.
struct SkeletonPulse: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var dim = false

    func body(content: Content) -> some View {
        content
            .opacity(dim ? 0.55 : 1)
            .animation(reduceMotion ? nil : .easeInOut(duration: 1.2).repeatForever(autoreverses: true), value: dim)
            .onAppear { dim = true }
            .allowsHitTesting(false)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Loading")
    }
}

extension View {
    func skeletonPulse() -> some View { modifier(SkeletonPulse()) }
}

/// The only spinner, and only inside the control that's waiting: a button while its call runs, a
/// row's status while it works. Screens and sections show skeletons instead.
///
///     Button { save() } label: { if saving { InlineSpinner() } else { Text("Save") } }
struct InlineSpinner: View {
    var size: ControlSize = .regular
    var tint: Color? = nil

    init(_ size: ControlSize = .regular, tint: Color? = nil) {
        self.size = size
        self.tint = tint
    }

    var body: some View {
        ProgressView()
            .controlSize(size)
            .tint(tint)
    }
}

/// Rows that open something: Apple's list highlight while pressed (a wash behind the row), dimmed
/// when disabled. Use it instead of `.plain` for whole-row buttons outside a `List`.
struct RowButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(Rectangle())
            .background {
                RoundedRectangle(cornerRadius: Radius.lg, style: .continuous)
                    .fill(Color.washMuted)
                    .padding(.horizontal, -Spacing.xs)
                    .opacity(configuration.isPressed ? 1 : 0)
            }
            .opacity(isEnabled ? 1 : 0.4)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

extension ButtonStyle where Self == RowButtonStyle {
    /// A whole row that opens something.
    static var row: RowButtonStyle { RowButtonStyle() }
}

#Preview("Skeletons") {
    ScrollView {
        VStack(spacing: Spacing.section) {
            SkeletonHeader()
            SkeletonRows(count: 4)
            SkeletonRows(count: 4, art: .number)
            SkeletonTiles()
        }
    }
    .nightSky()
}
