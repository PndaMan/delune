import SwiftUI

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
