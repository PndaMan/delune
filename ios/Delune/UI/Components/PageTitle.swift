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

/// A section header in sentence case, with an optional quiet action on the right ("All downloads").
struct SectionHeader: View {
    var title: String
    var actionTitle: String?
    var action: (() -> Void)?

    init(_ title: String, actionTitle: String? = nil, action: (() -> Void)? = nil) {
        self.title = title
        self.actionTitle = actionTitle
        self.action = action
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title)
                .plexStyle(.section)
                .foregroundStyle(.ink)
                .textCase(nil)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: Spacing.xs)
            if let actionTitle, let action {
                Button(action: action) {
                    HStack(spacing: 4) {
                        Text(actionTitle)
                        Image(systemName: "arrow.right").font(.system(size: 12, weight: .semibold))
                    }
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.top, Spacing.xl)
        .padding(.bottom, Spacing.xxs)
        // Line up with the page title and the rows, not the system header inset.
        .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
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
        SectionHeader("On the way", actionTitle: "All downloads") {}
        SectionHeader("Best copies")
        Spacer()
    }
    .padding(.horizontal, Spacing.page)
    .nightSky()
}
