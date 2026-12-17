import Observation
import SwiftUI

/// The Profile tab's navigation, so links and demo screenshots can push into it. Settings and
/// Soulseek both push here, so the path holds either kind of route.
@MainActor
@Observable
final class SettingsNavigation {
    static let shared = SettingsNavigation()
    var path = NavigationPath()
    /// The "Pair a phone" sheet.
    var pairing = false
}

/// The Profile tab: who you are, the albums Explore listens to, your own settings as flat rows,
/// then the server for people allowed to run it, then this iPhone. No cards and no blurbs.
struct SettingsView: View {
    @Environment(AppModel.self) private var app
    @State private var navigation = SettingsNavigation.shared
    @State private var confirmingDisconnect = false
    @State private var confirmingSignOut = false
    /// Concerts this server can look up, and your city; nil until asked or when it can't.
    @State private var concerts: Concerts?

    private var version: String {
        let short = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
        let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? ""
        return "\(short) (\(build))"
    }

    private var serverHost: String { DemoMode.isOn ? "music.example.com" : (Store.server?.host() ?? "") }
    private var canSignOut: Bool { app.me?.mode == .navidrome && !Store.pairedWithCode }
    private var runsServer: Bool { app.canPeople || app.canSettings || app.canSoulseek || app.canDelete || app.canApprove }
    private var diary: DiaryModel { DiaryModel.shared }

    var body: some View {
        NavigationStack(path: $navigation.path) {
            List {
                if let me = app.me {
                    Button { navigation.path.append(SettingsRoute.account) } label: {
                        VStack(spacing: Spacing.xs) {
                            AvatarView(username: me.username, version: me.avatar, size: 96)
                            Text(me.mode == .open ? "delune" : me.username.firstName)
                                .font(.plex(size: 28, weight: .bold, relativeTo: .title))
                                .tracking(-0.5)
                                .foregroundStyle(.ink)
                                .padding(.top, Spacing.xs)
                            Text(me.mode == .open ? "Open mode" : (me.role ?? Role.of(admin: me.admin, me.permissions)).label)
                                .font(.plex(.detail))
                                .foregroundStyle(.inkSecondary)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Spacing.s)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityHint("Your account")
                    .titleRow()
                }

                if app.canExplore, !ExploreModel.shared.seeds.isEmpty {
                    SeedShelf().titleRow()
                }

                Section {
                    link(.playlists, "Playlists", "music.note.list",
                         value: app.playlists.loaded && !app.playlists.summaries.isEmpty ? "\(app.playlists.summaries.count)" : nil)
                    if !diary.unavailable {
                        link(.diary, "Diary", "star", value: diary.loaded ? String(diary.entries.count) : nil)
                    }
                    link(.notifications, "Notifications", "bell")
                    link(.appearance, "Appearance", "paintpalette")
                    if concerts?.available == true {
                        link(.concerts, "Concerts", "ticket", value: concerts?.city ?? "Off")
                    }
                    if app.me?.mode == .navidrome, app.canHunt {
                        SettingsToggle(title: "Auto-create playlists", isOn: Binding(
                            get: { app.autoPlaylists },
                            set: { on in Task { await app.setAutoPlaylists(on) } }
                        ))
                        .flatListRow()
                    }
                    Button { navigation.pairing = true } label: {
                        SettingsLabel(title: "Pair a phone", systemImage: "qrcode")
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                    link(.server, "Server", "server.rack", value: serverHost)
                }

                if runsServer {
                    Section {
                        if app.canDelete || app.canPeople || app.canSettings || app.canApprove {
                            link(.libraryHub, "Library", "books.vertical.fill")
                        }
                        if app.canPeople { link(.people, "People", "person.2") }
                        if app.canSoulseek {
                            link(.soulseek, "Soulseek", "globe.europe.africa", value: app.soulseek?.state == .online ? "Online" : app.soulseek?.summary)
                        }
                        if app.canSettings {
                            link(.health, "Health", "heart.text.square")
                            link(.transfers, "Downloads", "arrow.down.to.line")
                            link(.sharing, "Sharing", "point.3.connected.trianglepath.dotted")
                            link(.automation, "Automation", "gearshape.2")
                            link(.library, "Library and imports", "books.vertical")
                            link(.connections, "Connections", "powerplug")
                            link(.sources, "Other sources", "globe")
                        }
                    } header: {
                        SettingsHeader("Server")
                    }
                }

                Section {
                    SettingsValue(title: "Version", value: version).flatListRow()
                    if app.me?.admin == true, let explore = ExploreModel.shared.explore,
                       let reason = explore.reasonDetail ?? explore.reason {
                        SettingsValue(title: "Explore", value: reason).flatListRow()
                        if let at = explore.reasonAt {
                            SettingsValue(title: "Explore tried", value: Date(timeIntervalSince1970: TimeInterval(at))
                                .formatted(date: .abbreviated, time: .shortened)).flatListRow()
                        }
                    }
                    if canSignOut {
                        Button { confirmingSignOut = true } label: {
                            SettingsLabel(title: "Sign out", systemImage: "rectangle.portrait.and.arrow.right")
                        }
                        .buttonStyle(.plain)
                        .flatListRow()
                    }
                    Button { confirmingDisconnect = true } label: {
                        HStack(spacing: 14) {
                            Image(systemName: "xmark.circle").frame(width: 26)
                            Text("Disconnect from this server")
                        }
                        .font(.plex(.rowTitle))
                        .foregroundStyle(.danger)
                        .padding(.vertical, 12)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                } header: {
                    SettingsHeader("This iPhone")
                }

                Color.clear.frame(height: Spacing.xxl).titleRow()
            }
            .listStyle(.plain)
            .listSectionSeparator(.hidden)
            .nightSky()
            .deluneTopBar("Profile")
            .navigationDestination(for: SettingsRoute.self) { route in
                destination(route)
            }
            .confirmationDialog("Disconnect from \(serverHost)?", isPresented: $confirmingDisconnect, titleVisibility: .visible) {
                Button("Disconnect", role: .destructive) {
                    Haptics.light()
                    Task { await app.disconnect() }
                }
            }
            .confirmationDialog("Sign out?", isPresented: $confirmingSignOut, titleVisibility: .visible) {
                Button("Sign out", role: .destructive) { Task { await app.signOut() } }
            }
            .task { if app.canExplore, ExploreModel.shared.explore == nil { await ExploreModel.shared.refresh() } }
            .task(id: navigation.path.count) {
                if navigation.path.isEmpty { concerts = try? await app.api { try await $0.concerts() } }
            }
            .task { if !diary.loaded { await diary.refresh() } }
            .task { if !app.playlists.loaded { await app.playlists.refresh() } }
        }
        .glassSheet(isPresented: $navigation.pairing, detents: [.large]) { PairPhoneSheet() }
    }

    private func link(_ route: SettingsRoute, _ title: String, _ systemImage: String, value: String? = nil) -> some View {
        NavigationLink(value: route) {
            SettingsLabel(title: title, systemImage: systemImage, value: value)
        }
        .flatListRow()
    }

    @ViewBuilder
    private func destination(_ route: SettingsRoute) -> some View {
        switch route {
        case .account: AccountSettings()
        case .notifications: NotificationSettings()
        case .appearance: AppearanceSettings()
        case .server: ServerSettings()
        case .health: HealthSettings()
        case .people: PeopleSettings()
        case .person(let username): PersonSettings(username: username)
        case .memberDefaults: MemberDefaultsSettings()
        case .transfers: TransferSettings()
        case .sharing: SharingSettings()
        case .automation: AutomationSettingsView()
        case .library: LibrarySettings()
        case .connections: ConnectionSettings()
        case .sources: SourcesSettings()
        case .libraryHub: LibraryHubSettings()
        case .duplicates: DuplicatesSettings()
        case .tags: TagsSettings()
        case .storage: StorageSettings()
        case .concerts: ConcertSettings()
        case .upgrades: UpgradesView()
        case .diary: DiaryView()
        case .diaryAlbum(let id): DiaryAlbumView(albumID: id)
        case .diaryConflicts: DiaryConflictsView()
        case .playlists: PlaylistsView()
        case .playlist(let id): SavedPlaylistView(id: id)
        case .playlistMissing(let id): MissingView(id: id)
        case .soulseek:
            if app.canSoulseek {
                SoulseekScreen()
            } else {
                EmptyState("Soulseek is for admins", illumination: 0.1).nightSky().detailPage("")
            }
        }
    }
}

#Preview {
    SettingsView()
        .environment(AppModel.shared)
        .environment(Router.shared)
}
