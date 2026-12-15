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

/// Spacing on a 4 pt grid.
enum Spacing {
    static let xxs: CGFloat = 4
    static let xs: CGFloat = 8
    static let s: CGFloat = 12
    static let m: CGFloat = 16
    static let l: CGFloat = 20
    static let xl: CGFloat = 24
    static let xxl: CGFloat = 32
    /// Between page sections.
    static let section: CGFloat = 40
    /// Left and right page margin.
    static let page: CGFloat = 20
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
