import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Where Settings can push. Admin groups only show for people who manage delune.
enum SettingsRoute: Hashable, Sendable {
    case account, devices, notifications, appearance, server
    case health, people, person(String), memberDefaults, transfers, sharing, automation, library, connections, sources
    /// Deezer, Qobuz, Tidal and YouTube Music with the admin's own account.
    case integrations
    case soulseek
    case libraryHub, duplicates, mixedQuality, tags, storage, splitAlbums, splitAlbum(String), unplayed, upgrades
    case concerts
    /// The album diary, and one album in it (by Navidrome id).
    case diary, diaryAlbum(String)
    /// Saved playlists, one of them, and what it's missing.
    case playlists, playlist(String), playlistMissing(String)
    case naming, follows, bandcamp, linkedAccounts
    case services
}

/// Profile's navigation, so links and demo screenshots can push into it. Settings and Soulseek
/// both push here, so the path holds either kind of route. It outlives the sheet: the avatar
/// opens Profile where it was left, and only a link (or signing out) starts it again at the top.
@MainActor
@Observable
final class SettingsNavigation {
    @OnePerLaunch static var shared = SettingsNavigation()
    var path = NavigationPath()

    /// Back to Profile's top.
    func reset() { path = NavigationPath() }
}

/// Where a service is set up in this app (Apple Settings: the row is the way in). Nil for the
/// ones there's nothing to set (MusicBrainz, Deezer) or that only the server's own setup sets.
extension ServiceStatus {
    var settingsRoute: SettingsRoute? {
        switch id {
        case "navidrome", "soulseek": .connections
        case "lastfm", "listenbrainz": .linkedAccounts
        case "bandcamp": .bandcamp
        case "soundcloud": .follows
        case "ntfy", "discord", "apns": .notifications
        case "ticketmaster": .concerts
        case "external": .sources
        default: nil
        }
    }
}
