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

/// Profile: who you are, the albums Explore listens to and what you keep, then Settings in the
/// order people reach for them: yours, then Soulseek, the library and the server for people
/// allowed to run them, then About. Server settings apply as they change. No cards, no blurbs.
struct SettingsView: View {
    @Environment(AppModel.self) private var app
    @State private var navigation = SettingsNavigation.shared
    @State private var confirmingDisconnect = false
    @State private var confirmingSignOut = false
    /// Concerts this server can look up, and your city; nil until asked or when it can't.
    @State private var concerts: Concerts?
    /// Why a switch here snapped back, under that switch.
    @State private var refused: [Preference: String] = [:]

    private enum Preference { case autoPlaylists, shareListening }

    private var version: String {
        let short = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
        let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? ""
        return "\(short) (\(build))"
    }

    private var serverHost: String { DemoMode.isOn ? "music.example.com" : (Store.server?.host() ?? "") }
    private var canSignOut: Bool { app.me?.mode == .navidrome && !Store.pairedWithCode }
    private var diary: DiaryModel { DiaryModel.shared }

    var body: some View {
        NavigationStack(path: $navigation.path) {
            List {
                if let me = app.me {
                    Button { navigation.path.append(SettingsRoute.account) } label: {
                        VStack(spacing: Spacing.xs) {
                            AvatarView(username: me.username, version: me.avatar, size: 96)
                            Text(me.mode == .open ? "delune" : me.username.firstName)
                                .font(.plex(.title, weight: .bold))
                                .tracking(TypeRole.title.tracking)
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

                // Yours: what you made and follow.
                Section {
                    link(.playlists, "Playlists", "music.note.list",
                         value: app.playlists.loaded && !app.playlists.summaries.isEmpty ? "\(app.playlists.summaries.count)" : nil)
                    if !diary.unavailable {
                        link(.diary, "Diary", "star", value: diary.loaded ? String(diary.entries.count) : nil)
                    }
                    if concerts?.available == true {
                        link(.concerts, "Concerts", "ticket", value: concerts?.city ?? "Off")
                    }
                    if app.me?.permissions.search ?? false { link(.follows, "Artists you follow", "person.wave.2") }
                    // Everyone else finds it under Library.
                    if !(app.canDelete || app.canPeople || app.canSettings || app.canApprove) {
                        link(.unplayed, "Never played", "moon.zzz")
                    }
                }

                // Settings for you, on every device you use.
                Section {
                    link(.account, "Account", "person.crop.circle")
                    link(.notifications, "Notifications", "bell")
                    link(.appearance, "Appearance", "paintpalette")
                    if app.me?.mode == .navidrome { link(.devices, "Devices", "iphone") }
                    if app.me?.mode == .navidrome, app.canHunt {
                        SettingsToggle(title: "Auto-create playlists", isOn: Binding(
                            get: { app.autoPlaylists },
                            set: { on in save(.autoPlaylists) { try await app.setAutoPlaylists(on) } }
                        ))
                        .flatListRow()
                        if let why = refused[.autoPlaylists] { SaveErrorRow(message: why).flatListRow() }
                    }
                    if app.me?.mode == .navidrome, app.canExplore {
                        // Off until turned on: Friends and Most played here on others' Explore.
                        SettingsToggle(title: "Share what I play", isOn: Binding(
                            get: { app.shareListening },
                            set: { on in save(.shareListening) { try await app.setShareListening(on) } }
                        ))
                        .flatListRow()
                        if let why = refused[.shareListening] { SaveErrorRow(message: why).flatListRow() }
                    }
                    Button { navigation.pairing = true } label: {
                        SettingsLabel(title: "Pair a phone", systemImage: "qrcode")
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                } header: {
                    SettingsHeader("Settings")
                }

                // The server, for people allowed to run it. Every change here applies at once.
                // Soulseek itself has its own tab; these are its server settings.
                if app.canSettings {
                    Section {
                        link(.sharing, "Sharing", "point.3.connected.trianglepath.dotted")
                        link(.transfers, "Downloads", "arrow.down.to.line")
                    } header: {
                        SettingsHeader("Soulseek")
                    }
                }

                if app.canDelete || app.canPeople || app.canSettings || app.canApprove {
                    Section {
                        link(.libraryHub, "Library", "books.vertical.fill")
                        if app.canSettings {
                            link(.library, "Imports", "square.and.arrow.down")
                            link(.automation, "Automation", "gearshape.2")
                        }
                    } header: {
                        SettingsHeader("Library")
                    }
                }

                if app.canPeople || app.canSettings {
                    Section {
                        if app.canPeople { link(.people, "People", "person.2") }
                        if app.canSettings {
                            link(.connections, "Connections", "powerplug")
                            link(.sources, "Other sources", "globe")
                            link(.services, "Services", "waveform.path.ecg")
                            link(.health, "Health", "heart.text.square")
                        }
                    } header: {
                        SettingsHeader("Server")
                    }
                }

                Section {
                    link(.server, "Server", "server.rack", value: serverHost)
                    SettingsValue(title: "Version", value: version).flatListRow()
                    if app.me?.admin == true, let explore = ExploreModel.shared.explore,
                       let reason = explore.reasonDetail ?? explore.reason {
                        SettingsValue(title: "Explore", value: reason).flatListRow()
                        if let at = explore.reasonAt {
                            SettingsValue(title: "Explore tried", value: Date(timeIntervalSince1970: TimeInterval(at))
                                .formatted(date: .abbreviated, time: .shortened)).flatListRow()
                        }
                    }
                } header: {
                    SettingsHeader("About")
                }

                // Leaving: once, as buttons, at the very end.
                GlassEffectContainer(spacing: Spacing.xs) {
                    HStack(spacing: Spacing.xs) {
                        if canSignOut {
                            Button { confirmingSignOut = true } label: {
                                Text("Sign out").font(.plex(.bodyMedium)).frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.glass)
                        }
                        Button(role: .destructive) { confirmingDisconnect = true } label: {
                            Text("Disconnect").font(.plex(.bodyMedium)).frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.glass)
                        .tint(.danger)
                    }
                    .controlSize(.large)
                }
                .padding(.top, Spacing.xl)
                .titleRow()

                Color.clear.frame(height: Spacing.xxl).titleRow()
            }
            .listStyle(.plain)
            .listSectionSeparator(.hidden)
            .nightSky()
            .deluneTopBar("Profile")
            .navigationDestination(for: SettingsRoute.self) { route in
                destination(route)
            }
            // Album rows in the library's pages open the album, as in Search.
            .searchDestinations()
            .confirmationDialog("Disconnect from \(serverHost)?", isPresented: $confirmingDisconnect, titleVisibility: .visible) {
                Button("Disconnect", role: .destructive) {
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

    /// Live save: the switch moves now, and snaps back with the reason under it if it didn't go.
    private func save(_ which: Preference, _ change: @escaping @MainActor () async throws -> Void) {
        refused[which] = nil
        Task {
            do {
                try await change()
            } catch {
                guard !APIError.from(error).isCancelled else { return }
                Haptics.error()
                withAnimation(.smooth) { refused[which] = APIError.message(error) }
            }
        }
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
        case .devices: DevicesSettings()
        case .notifications: NotificationSettings()
        case .appearance: AppearanceSettings()
        case .server: ServerSettings()
        case .health: HealthSettings()
        case .services: ServicesSettings()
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
        case .mixedQuality: MixedQualitySettings()
        case .tags: TagsSettings()
        case .splitAlbums: SplitAlbumsView()
        case .splitAlbum(let id): SplitAlbumView(id: id)
        case .storage: StorageSettings()
        case .unplayed: UnplayedSettings()
        case .concerts: ConcertSettings()
        case .upgrades: UpgradesView()
        case .diary: DiaryView()
        case .diaryAlbum(let id): DiaryAlbumView(albumID: id)
        case .playlists: PlaylistsView()
        case .playlist(let id): SavedPlaylistView(id: id)
        case .playlistMissing(let id): MissingView(id: id)
        case .naming: NamingSettingsView()
        case .follows: FollowsSettings()
        case .bandcamp: BandcampSettingsView()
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
