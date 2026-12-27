import Foundation

/// Who may open which Profile page, the same gates Profile's rows use. A link to a page someone
/// can't use (a member opening `/settings/people`) lands on Profile instead of a page that can
/// only say no.
extension SettingsRoute {
    /// Whether `me` may open this page. Nobody signed in yet: let the page itself ask.
    func allowed(for me: Me?) -> Bool {
        guard let me else { return true }
        let can = me.permissions
        switch self {
        case .people, .person, .memberDefaults:
            return can.people
        case .sharing, .transfers, .automation, .library, .connections, .sources, .integrations, .services, .health,
             .naming:
            return can.settings
        case .soulseek:
            return can.soulseek
        case .libraryHub, .duplicates, .mixedQuality, .tags, .storage, .splitAlbums, .splitAlbum:
            return can.delete || can.people || can.settings || can.approve
        case .upgrades:
            return can.approve
        case .devices:
            return me.mode == .navidrome
        case .follows:
            return can.search
        default:
            return true
        }
    }
}
