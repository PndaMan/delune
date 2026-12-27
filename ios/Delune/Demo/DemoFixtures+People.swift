import Foundation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Demo answers for People, invites, password resets, the server's addresses and your own
/// preferences. These routes come first, so they win over older ones for the same path.
extension DemoFixtures {
    private static func peopleRoute(
        _ method: String, _ path: String, _ answer: @escaping @Sendable (DemoRequest) -> Response
    ) -> Route {
        Route(method: method, pattern: path.split(separator: "/").map(String.init), answer: answer)
    }

    static var peopleRoutes: [Route] {
        [
            peopleRoute("GET", "/users") { _ in .ok(people) },
            peopleRoute("PUT", "/users/approval") { _ in .ok(people) },
            peopleRoute("GET", "/users/defaults") { _ in .ok(MemberDefaults.standard) },
            peopleRoute("PUT", "/users/defaults") { _ in .ok(MemberDefaults.standard) },
            peopleRoute("POST", "/users") { _ in .ok(people) },
            peopleRoute("PUT", "/users/:name/permissions") { _ in .ok(people) },
            peopleRoute("PUT", "/users/:name/role") { _ in .ok(people) },
            peopleRoute("PUT", "/users/:name/quota") { _ in .ok(people) },
            peopleRoute("PUT", "/users/:name/navidrome-admin") { _ in .ok(people) },
            peopleRoute("DELETE", "/users/:name/sessions") { _ in .ok(people) },
            peopleRoute("DELETE", "/users/:name") { _ in .ok(people) },
            peopleRoute("POST", "/users/:name/password") { request in
                let sent = (try? JSONSerialization.jsonObject(with: request.body ?? Data()) as? [String: Any])?["password"] as? String
                return .ok(NewPassword(username: request.segments[1], password: sent ?? "harbor-velvet-comet"))
            },
            peopleRoute("GET", "/settings/server") { _ in .ok(addresses) },
            peopleRoute("PUT", "/settings/server") { _ in .ok(addresses) },
            peopleRoute("PUT", "/session/preferences") { request in
                .json(String(data: request.body ?? Data(), encoding: .utf8) ?? "{}")
            },
        ]
    }

    static var addresses: ServerAddresses {
        ServerAddresses(
            publicUrl: "https://delune.example.com", publicUrlLocked: DemoMode.screen == .serverSettingsLocked,
            navidromeUrl: "https://music.example.com", iosAppUrl: "https://testflight.apple.com/join/MOONLIT", trashDays: 30)
    }

    static let people = People(
        requireApproval: true,
        people: [
            Person(username: "aidan", name: "Aidan Murphy", admin: true, permissions: .all, role: .admin,
                   lastLogin: ago(minutes: 3), avatar: nil, sessions: 3),
            Person(username: "maya", name: "Maya Okafor", admin: false, permissions: Role.member.permissions!, role: .member,
                   quota: Quota(albumsPerDay: 5, atOnce: 3), albumsToday: 2, active: 0,
                   lastLogin: ago(minutes: 60 * 2), avatar: nil, sessions: 2),
            Person(username: "jonah", name: "Jonah Reyes", admin: false, permissions: Role.manager.permissions!, role: .manager,
                   quota: .none, albumsToday: 0, active: 0, lastLogin: ago(minutes: 60 * 26), avatar: nil, sessions: 1),
            Person(username: "mia", name: "Mia Chen", admin: false, permissions: Role.manager.permissions!, role: .manager,
                   quota: Quota(albumsPerDay: 10, atOnce: nil), albumsToday: 1, active: 0,
                   lastLogin: ago(minutes: 60 * 5), avatar: nil, sessions: 2),
            Person(username: "priya", name: "Priya Shah", admin: false, permissions: Role.listener.permissions!, role: .listener,
                   quota: Quota(albumsPerDay: 5, atOnce: nil), albumsToday: 0, active: 0,
                   lastLogin: ago(minutes: 60 * 24 * 3), avatar: nil, sessions: 1),
            Person(username: "theo", name: "Theo", admin: false,
                   permissions: Permissions(search: true, download: true, request: true, delete: true), role: .custom,
                   quota: Quota(albumsPerDay: 5, atOnce: 2), albumsToday: 3, active: 2,
                   lastLogin: ago(minutes: 40), avatar: nil, sessions: 1),
            Person(username: "nan", name: nil, admin: false, permissions: Role.member.permissions!, role: .member,
                   quota: Quota(albumsPerDay: 5, atOnce: nil), albumsToday: 0, active: 0, lastLogin: 0, avatar: nil, sessions: 0),
        ],
        defaults: .standard)

    /// Who is looking: Aidan (a Navidrome admin), or Jonah (a manager) for the read-only screens.
    static var viewer: Me {
        switch DemoMode.screen {
        case .albumAsk, .albumGapsListener, .downloadsListener, .huntListener, .searchListener:
            Me(username: "priya", admin: false, permissions: Role.listener.permissions!, role: .listener, quota: .none,
               albumsToday: 0, active: 0, canImport: false, mode: .navidrome, preferences: demoPreferences, avatar: nil, token: nil)
        case .playlistImportListener:
            // Searches and asks, but doesn't download: Ask for N albums where Get would be.
            Me(username: "priya", admin: false, permissions: Permissions(search: true, request: true), role: .custom, quota: .none,
               albumsToday: 0, active: 0, canImport: false, mode: .navidrome, preferences: demoPreferences, avatar: nil, token: nil)
        case .libraryHubMember:
            // Looks after people, and may not delete: nothing to check or fix.
            Me(username: "jonah", admin: false, permissions: Permissions(search: true, request: true, people: true), role: .custom,
               quota: .none, albumsToday: 0, active: 0, canImport: false, mode: .navidrome, preferences: demoPreferences, avatar: nil,
               token: nil)
        case .personReadOnly, .serverSettingsReadOnly:
            Me(username: "jonah", admin: false, permissions: Role.manager.permissions!, role: .manager, quota: .none,
               albumsToday: 0, active: 0, canImport: true, mode: .navidrome, preferences: demoPreferences, avatar: nil, token: nil)
        default:
            Me(username: "aidan", admin: true, permissions: .all, role: .admin, quota: .none, albumsToday: 0, active: 0,
               canImport: true, mode: .navidrome, preferences: demoPreferences, avatar: nil, token: nil,
               external: ExternalDownloader(name: "yt-dlp", ready: true),
               integrations: [IntegrationDownloader(provider: "deezer", name: "Deezer")])
        }
    }

    static let demoPreferences = Preferences(
        autoPlaylists: false, quality: .lossless,
        sources: [
            SourceChoice(source: "soulseek", enabled: true),
            SourceChoice(source: "bandcamp", enabled: true),
            SourceChoice(source: "sound-cloud", enabled: false),
        ])
}

#if canImport(SwiftUI)
extension Router {
    /// People, invites and the server's addresses (see `openDemoScreen(_:)`).
    func openPeopleDemoScreen(_ screen: DemoScreen) {
        go(.settings)
        let path: [SettingsRoute] = switch screen {
        case .people, .invite, .inviteDone: [.people]
        case .person, .resetPassword: [.people, .person("maya")]
        case .personReadOnly: [.people, .person("mia")]
        case .memberDefaults: [.people, .memberDefaults]
        case .serverSettings, .serverSettingsLocked, .serverSettingsReadOnly: [.server]
        case .accountSources: [.account]
        case .devices: [.devices]
        default: []
        }
        SettingsNavigation.shared.path = NavigationPath(path)
    }
}
#endif
