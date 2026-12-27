import Foundation

/// Profile's settings, in the order people look for things: yours first, then what someone running
/// delune manages, by task, then About. The web has the same sections in the same order
/// (web/src/lib/settings-outline.ts; web/test/ios-consistency.test.ts checks). Which rows someone
/// sees follows the permissions the server hands out, the same gates `SettingsRoute.allowed` uses.
enum SettingsOutline {
    enum Section: String, CaseIterable, Sendable {
        case you, music, library, soulseek, server, about

        var title: String {
            switch self {
            case .you: "You"
            case .music: "Getting music"
            case .library: "Library"
            case .soulseek: "Soulseek"
            case .server: "Server"
            case .about: "About"
            }
        }
    }

    /// Who sees a row.
    enum Gate: Sendable {
        case anyone, navidrome, settings, people
        /// Tidying, storage, upgrades or import options.
        case library
        /// Everyone who doesn't see Library: they find Never played among their own settings.
        case notLibrary

        func admits(_ me: Me?) -> Bool {
            let can = me?.permissions
            let library = can.map { $0.settings || $0.delete || $0.people || $0.approve } ?? false
            switch self {
            case .anyone: return true
            case .navidrome: return me?.mode == .navidrome
            case .settings: return can?.settings ?? false
            case .people: return can?.people ?? false
            case .library: return library
            case .notLibrary: return !library
            }
        }
    }

    struct Row: Hashable, Sendable {
        let route: SettingsRoute
        let title: String
        let systemImage: String
    }

    struct Group: Identifiable, Sendable {
        let section: Section
        let rows: [Row]
        var id: Section { section }
        var title: String { section.title }
    }

    private static let all: [(section: Section, gate: Gate, row: Row)] = [
        (.you, .anyone, Row(route: .account, title: "Account", systemImage: "person.crop.circle")),
        (.you, .anyone, Row(route: .linkedAccounts, title: "Linked accounts", systemImage: "link")),
        (.you, .anyone, Row(route: .notifications, title: "Notifications", systemImage: "bell")),
        (.you, .anyone, Row(route: .appearance, title: "Appearance", systemImage: "paintpalette")),
        (.you, .navidrome, Row(route: .devices, title: "Devices", systemImage: "iphone")),
        (.you, .notLibrary, Row(route: .unplayed, title: "Never played", systemImage: "moon.zzz")),
        (.music, .settings, Row(route: .integrations, title: "Integrations", systemImage: "waveform")),
        (.music, .settings, Row(route: .sources, title: "Other sources", systemImage: "globe")),
        (.music, .settings, Row(route: .automation, title: "Automation", systemImage: "gearshape.2")),
        (.library, .library, Row(route: .libraryHub, title: "Library", systemImage: "books.vertical.fill")),
        (.library, .settings, Row(route: .library, title: "Imports", systemImage: "square.and.arrow.down")),
        (.soulseek, .settings, Row(route: .sharing, title: "Sharing", systemImage: "point.3.connected.trianglepath.dotted")),
        (.soulseek, .settings, Row(route: .transfers, title: "Downloads", systemImage: "arrow.down.to.line")),
        (.server, .people, Row(route: .people, title: "People", systemImage: "person.2")),
        (.server, .settings, Row(route: .connections, title: "Connections", systemImage: "powerplug")),
        (.server, .settings, Row(route: .services, title: "Services", systemImage: "waveform.path.ecg")),
        (.server, .settings, Row(route: .health, title: "Health", systemImage: "heart.text.square")),
        (.about, .anyone, Row(route: .server, title: "Server", systemImage: "server.rack")),
    ]

    /// The sections `me` sees, each with its rows; empty sections left out.
    static func groups(for me: Me?) -> [Group] {
        Section.allCases.compactMap { section in
            let rows = all.filter { $0.section == section && $0.gate.admits(me) }.map(\.row)
            return rows.isEmpty ? nil : Group(section: section, rows: rows)
        }
    }
}

extension SettingsRoute {
    /// The pages a link to this one opens, so back goes where a tap would have come from.
    var stack: [SettingsRoute] {
        switch self {
        case .bandcamp: [.linkedAccounts, .bandcamp]
        case .naming: [.library, .naming]
        default: [self]
        }
    }
}
