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
    var detents: (Item) -> Set<PresentationDetent>
    @ViewBuilder var sheet: (Item) -> SheetContent

    func body(content: Content) -> some View {
        content.sheet(item: $item) { item in
            sheet(item)
                .toastHost()
                .presentationDetents(detents(item))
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
                .toastHost()
                .presentationDetents(detents)
                .presentationDragIndicator(.visible)
                .presentationContentInteraction(.resizes)
                .preferredColorScheme(Look.shared.colorScheme)
                .tint(.brand)
        }
    }
}

/// The top of a sheet: a title and a glass close button.
struct SheetHeader: View {
    var title: String
    @Environment(\.dismiss) private var dismiss

    init(_ title: String) { self.title = title }

    var body: some View {
        HStack {
            Text(title).plexStyle(.headline).foregroundStyle(.ink)
            Spacer()
            Button("Close", systemImage: "xmark") { dismiss() }
                .labelStyle(.iconOnly)
                .buttonStyle(.glass)
                .buttonBorderShape(.circle)
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.l)
        .padding(.bottom, Spacing.xs)
    }
}

#Preview {
    @Previewable @State var showing = true
    Button("Show") { showing = true }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .nightSky()
        .glassSheet(isPresented: $showing) {
            VStack(alignment: .leading) {
                SheetHeader("Wishlist")
                Spacer()
            }
        }
}
