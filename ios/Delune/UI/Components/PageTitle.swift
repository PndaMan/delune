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
struct SectionHeader: View {
    var title: String
    var action: (() -> Void)?

    init(_ title: String, action: (() -> Void)? = nil) {
        self.title = title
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
        .padding(.top, Spacing.xl)
        .padding(.bottom, Spacing.xxs)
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

/// Every pushed page and sheet: the title is big in the content (`PageTitle`, a hero, `SheetTitle`),
/// not repeated in the bar. The bar's title still names the next page's back button and the long-press
/// back menu (round 10, rule 5).
struct DetailPageModifier: ViewModifier {
    var title: String

    func body(content: Content) -> some View {
        content
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    Color.clear.frame(width: 1, height: 1).accessibilityHidden(true)
                }
                .sharedBackgroundVisibility(.hidden)
            }
    }
}

extension View {
    /// Names a pushed page (or sheet) without a second title in the bar. See `DetailPageModifier`.
    func detailPage(_ title: String) -> some View { modifier(DetailPageModifier(title: title)) }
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
