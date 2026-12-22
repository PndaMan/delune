import SwiftUI

/// The big title at the top of a tab: 34 pt bold Plex, tight tracking, optional trailing control.
struct PageTitle<Trailing: View>: View {
    var title: String
    @ViewBuilder var trailing: Trailing

    init(_ title: String, @ViewBuilder trailing: () -> Trailing = { EmptyView() }) {
        self.title = title
        self.trailing = trailing()
    }

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.s) {
            Text(title)
                .plexStyle(.display)
                .foregroundStyle(.ink)
                .lineLimit(1)
                .minimumScaleFactor(0.8)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            trailing
        }
        .padding(.top, Spacing.xs)
        .padding(.bottom, Spacing.xs)
    }
}

/// A section header in sentence case. With an action, the whole header is a button and a chevron
/// follows the title ("Because you play Untrue ›"), opening the full list.
///
/// Spacing (docs/ui-rounds/round-8/spacing-scale.md): in a stack it sits `Spacing.group` below what
/// comes before. As a plain `List`'s section header (`inList: true`) the list already puts its own
/// header inset above it (about 22 pt), and the row before ends on its 12 pt padding, so it adds
/// nothing on top: about 34 below the last row, 30 below a page title, and the next row's own 12 pt
/// padding is the header-to-content gap.
struct SectionHeader: View {
    var title: String
    var inList: Bool
    var action: (() -> Void)?

    init(_ title: String, inList: Bool = false, action: (() -> Void)? = nil) {
        self.title = title
        self.inList = inList
        self.action = action
    }

    var body: some View {
        Group {
            if let action {
                Button(action: action) {
                    HStack(alignment: .center, spacing: Spacing.xs) {
                        label
                        Image(systemName: "chevron.right")
                            .font(.glyph(.body, weight: .bold))
                            .foregroundStyle(.inkTertiary)
                            .padding(.top, Spacing.hair)
                        Spacer(minLength: 0)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(.isHeader)
            } else {
                HStack(alignment: .firstTextBaseline) {
                    label
                    Spacer(minLength: 0)
                }
            }
        }
        .padding(.top, inList ? 0 : Spacing.group)
        .padding(.bottom, inList ? 0 : Spacing.xxs)
        // Line up with the page title and the rows, not the system header inset.
        .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
    }

    private var label: some View {
        Text(title)
            .plexStyle(.section)
            .foregroundStyle(.ink)
            .textCase(nil)
            .lineLimit(1)
            .accessibilityAddTraits(.isHeader)
    }
}

#Preview {
    VStack(alignment: .leading) {
        PageTitle("Downloads") {
            Button("Add", systemImage: "plus") {}
                .labelStyle(.iconOnly)
                .buttonStyle(.glassProminent)
                .buttonBorderShape(.circle)
        }
        SectionHeader("On the way") {}
        SectionHeader("Best copies")
        Spacer()
    }
    .padding(.horizontal, Spacing.page)
    .nightSky()
}
