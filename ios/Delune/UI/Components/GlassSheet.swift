import SwiftUI

/// Sheets the same everywhere: Liquid Glass at partial heights (the iOS 26 default), a grabber,
/// the app's look inside, and a title-plus-close header when asked for.
///
/// Every sheet closes with a pull down. So nothing inside one uses pull to refresh (the two
/// fight over the same gesture): sheets stay current from live updates (`AppModel.handle(topic:)`,
/// `.onTopic`) and reload when they appear. Drags resize the sheet before they scroll its
/// content, as in the system's own sheets, so a pull down from the top always closes it.
struct GlassSheetModifier<Item: Identifiable, SheetContent: View>: ViewModifier {
    @Binding var item: Item?
    /// Nil: the sheet sizes itself to what's in it (`FittedSheetScroll`).
    var detents: (Item) -> Set<PresentationDetent>?
    @ViewBuilder var sheet: (Item) -> SheetContent

    func body(content: Content) -> some View {
        content.sheet(item: $item) { item in
            sheet(item)
                // A hunt opened in here pushes instead of stacking a second sheet (`huntSheet`).
                .environment(\.inSheet, true)
                .toastHost()
                .modifier(SheetDetents(detents: detents(item)))
                .presentationDragIndicator(.visible)
                .presentationContentInteraction(.resizes)
                .preferredColorScheme(Look.shared.colorScheme)
                .tint(.brand)
        }
    }
}

extension View {
    /// Presents `sheet` for `item` with the app's sheet look.
    func glassSheet<Item: Identifiable, Sheet: View>(
        item: Binding<Item?>, detents: Set<PresentationDetent> = [.medium, .large],
        @ViewBuilder content: @escaping (Item) -> Sheet
    ) -> some View {
        modifier(GlassSheetModifier(item: item, detents: { _ in detents }, sheet: content))
    }

    /// Presents `sheet` for `item` with the app's sheet look, only as tall as what's in it: the
    /// sheet's content is a `FittedSheetScroll`, which measures itself.
    func fittedSheet<Item: Identifiable, Sheet: View>(
        item: Binding<Item?>, @ViewBuilder content: @escaping (Item) -> Sheet
    ) -> some View {
        modifier(GlassSheetModifier(item: item, detents: { _ in nil }, sheet: content))
    }

    /// Same, with heights that depend on what's shown.
    func glassSheet<Item: Identifiable, Sheet: View>(
        item: Binding<Item?>, detentsFor detents: @escaping (Item) -> Set<PresentationDetent>,
        @ViewBuilder content: @escaping (Item) -> Sheet
    ) -> some View {
        modifier(GlassSheetModifier(item: item, detents: detents, sheet: content))
    }

    /// Presents `content` while `isPresented` is true, with the app's sheet look.
    func glassSheet<Sheet: View>(
        isPresented: Binding<Bool>, detents: Set<PresentationDetent> = [.medium, .large],
        @ViewBuilder content: @escaping () -> Sheet
    ) -> some View {
        sheet(isPresented: isPresented) {
            content()
                .environment(\.inSheet, true)
                .toastHost()
                .presentationDetents(detents)
                .presentationDragIndicator(.visible)
                .presentationContentInteraction(.resizes)
                .preferredColorScheme(Look.shared.colorScheme)
                .tint(.brand)
        }
    }
}

/// Fixed heights, or none: then the content sets its own (`FittedSheetScroll`).
private struct SheetDetents: ViewModifier {
    var detents: Set<PresentationDetent>?

    func body(content: Content) -> some View {
        if let detents {
            content.presentationDetents(detents)
        } else {
            content
        }
    }
}

/// A sheet only as tall as what's in it, like the system's own (share, AirDrop, the App Store's
/// Get): no half-empty sheet under three lines. Taller than the screen allows, it scrolls. On a
/// pushed page (`fitted` false) it's a plain scroll view.
struct FittedSheetScroll<Content: View>: View {
    var fitted = true
    @ViewBuilder var content: Content

    @State private var contentHeight: CGFloat = 0
    @State private var barHeight: CGFloat = 0

    var body: some View {
        if fitted {
            scroll
                // The bar above (the close x and ⋯). A height detent already leaves room for the
                // home indicator, so the bottom inset isn't added again.
                .onGeometryChange(for: CGFloat.self) { $0.safeAreaInsets.top } action: { barHeight = $0 }
                .presentationDetents([.height(height)])
        } else {
            scroll
        }
    }

    private var scroll: some View {
        ScrollView {
            content
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { contentHeight = $0 }
        }
        .scrollBounceBehavior(.basedOnSize)
    }

    private var height: CGFloat {
        max(Self.minimum, (barHeight + contentHeight).rounded(.up))
    }

    /// Before the first measure: about a bar and three lines.
    static var minimum: CGFloat { 180 }
}

/// A sheet's close button: an x at its top left, which also closes on a swipe down (HIG Sheets).
/// Every sheet has one; Done or Save sits at the top right only when the sheet edits something.
struct SheetCloseButton: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Button("Close", systemImage: "xmark", role: .close) { dismiss() }
    }
}

extension View {
    /// The close x at the top left of a sheet, on the root of the sheet's `NavigationStack`.
    func sheetCloseButton() -> some View {
        toolbar {
            ToolbarItem(placement: .topBarLeading) { SheetCloseButton() }
        }
    }

    /// A sheet's bar: the close x at the top left, and `title` naming it for back and VoiceOver
    /// while `SheetTitle` shows it in the content.
    func sheetBar(_ title: String) -> some View {
        detailPage(title).sheetCloseButton()
    }
}

/// A sheet's title: 28 pt in the content, as on the web's sheets (type scale: `title`). The bar
/// keeps only the close x (`sheetBar`).
struct SheetTitle: View {
    var title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        Text(title)
            .plexStyle(.title)
            .foregroundStyle(.ink)
            .lineLimit(2)
            .accessibilityAddTraits(.isHeader)
            .padding(.vertical, Spacing.xs)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

#Preview {
    @Previewable @State var showing = true
    Button("Show") { showing = true }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .nightSky()
        .glassSheet(isPresented: $showing) {
            NavigationStack {
                List { SheetTitle("Wishlist").titleRow() }
                    .flatList()
                    .sheetBar("Wishlist")
            }
        }
}
