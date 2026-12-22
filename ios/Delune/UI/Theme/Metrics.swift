import SwiftUI

/// Corner radii (the web's base is 10). Covers use 10 small and 14 large; sheets 24.
enum Radius {
    static let sm: CGFloat = 6
    static let md: CGFloat = 8
    /// Rows, small covers (48-64 pt), fields.
    static let lg: CGFloat = 10
    /// Large covers, buttons.
    static let xl: CGFloat = 14
    /// Hero covers and the rare card.
    static let xxl: CGFloat = 18
    /// Sheets.
    static let sheet: CGFloat = 24
}

/// Spacing on a 4 pt grid, the same steps as the web's Tailwind scale (1 = 4 pt). See
/// docs/ui-rounds/round-8/spacing-scale.md. `DeluneTests` and web/test/spacing-scale.test.ts reject raw
/// numbers in `spacing:` and `.padding`; a line may opt out with `// spacing: <reason>`.
enum Spacing {
    /// Title to detail inside one row or block. Never between rows.
    static let hair: CGFloat = 2
    static let xxs: CGFloat = 4
    /// Icon to its label, chips in a row.
    static let xs: CGFloat = 8
    /// Art to text, and a row's top and bottom padding.
    static let s: CGFloat = 12
    static let m: CGFloat = 16
    static let l: CGFloat = 20
    /// Between groups inside a section.
    static let xl: CGFloat = 24
    static let xxl: CGFloat = 32
    /// Between page sections.
    static let section: CGFloat = 40
    /// Left and right page margin.
    static let page: CGFloat = 20
    /// The smallest tap target (HIG: 44 x 44 pt), whatever the glyph's size.
    static let hit: CGFloat = 44
    /// After the last row of a page, so it doesn't end on the tab bar.
    static let end: CGFloat = 64
    /// After the last row when a field or button floats over the bottom of the page.
    static let clearance: CGFloat = 120

    /// Role names (the steps above, named for where they go).
    static let group: CGFloat = xl
    static let rowPadding: CGFloat = s
    static let inline: CGFloat = s
}

/// Cover sizes used across screens.
enum CoverSize {
    /// Inbox, compact rows.
    static let small: CGFloat = 48
    /// Download, review and result rows.
    static let row: CGFloat = 56
    /// Home feed shelves.
    static let shelf: CGFloat = 148
}

extension View {
    /// Grows a small control's tap area to `Spacing.hit` (44 x 44 pt) without changing how it looks.
    func hitTarget() -> some View {
        frame(minWidth: Spacing.hit, minHeight: Spacing.hit).contentShape(.rect)
    }
}
