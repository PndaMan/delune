import Observation
import SwiftUI

/// Profile's navigation, so links and demo screenshots can push into it. Settings and Soulseek
/// both push here, so the path holds either kind of route. It outlives the sheet: the avatar
/// opens Profile where it was left, and only a link (or signing out) starts it again at the top.
@MainActor
@Observable
final class SettingsNavigation {
    static let shared = SettingsNavigation()
    var path = NavigationPath()

    /// Back to Profile's top.
    func reset() { path = NavigationPath() }
}

/// Profile: who you are, the albums Explore listens to and what you keep, then Settings as
/// `SettingsOutline` orders them: yours, then getting music, the library, Soulseek and the server
/// for people allowed to run them, then About. Everything applies as it changes. No cards, no blurbs.
/// Every page in here pushes in this one stack: nothing opens a second sheet over Profile, so a
/// swipe down always closes Profile itself and leaves its place for next time.
struct SettingsView: View {
    @Environment(AppModel.self) private var app
    @State private var navigation = SettingsNavigation.shared
    @State private var confirmingDisconnect = false
    @State private var confirmingSignOut = false
    /// Pair a phone, pushed. Not a route in the path: its code is only for now, so it goes when
    /// Profile closes.
    @State private var pairing = false
    /// Report a problem, pushed; the row shows once the server says it keeps reports.
    @State private var reporting = false
    @State private var canReport = false
    @State private var demoOpened = false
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
                }

                // Settings: yours, then what someone running delune manages, by task, then About.
                ForEach(SettingsOutline.groups(for: app.me)) { group in
                    Section {
                        ForEach(group.rows, id: \.self) { row in
                            link(row.route, row.title, row.systemImage, value: row.route == .server ? serverHost : nil)
                        }
                        switch group.section {
                        case .you: yourSwitches
                        case .about: about
                        default: EmptyView()
                        }
                    } header: {
                        SettingsHeader(group.title)
                    }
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
            .reportScreen("profile")
            .nightSky()
            .deluneTopBar("Profile")
            .navigationDestination(for: SettingsRoute.self) { route in
                destination(route).reportScreen("profile", route)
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
            .task {
                if !demoOpened, DemoMode.screen == .pairPhone || DemoMode.screen == .reportProblem {
                    demoOpened = true
                    pairing = DemoMode.screen == .pairPhone
                    reporting = DemoMode.screen == .reportProblem
                }
                canReport = await ReportProblemPage.available(on: app)
            }
            .navigationDestination(isPresented: $pairing) { PairPhonePage() }
            .navigationDestination(isPresented: $reporting) { ReportProblemPage() }
        }
    }

    /// Your own switches and pairing, under your settings' pages.
    @ViewBuilder
    private var yourSwitches: some View {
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
        Button { pairing = true } label: {
            SettingsLabel(title: "Pair a phone", systemImage: "qrcode")
        }
        .buttonStyle(.plain)
        .flatListRow()
    }

    /// The version, and why Explore last failed, for admins.
    @ViewBuilder
    private var about: some View {
        SettingsValue(title: "Version", value: version).flatListRow()
        if canReport {
            Button { reporting = true } label: {
                SettingsLabel(title: "Report a problem", systemImage: "exclamationmark.bubble")
            }
            .buttonStyle(.plain)
            .flatListRow()
        }
        if app.me?.admin == true, let explore = ExploreModel.shared.explore,
           let reason = explore.reasonDetail ?? explore.reason {
            SettingsValue(title: "Explore", value: reason).flatListRow()
            if let at = explore.reasonAt {
                SettingsValue(title: "Explore tried", value: Date(timeIntervalSince1970: TimeInterval(at))
                    .formatted(date: .abbreviated, time: .shortened)).flatListRow()
            }
        }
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
        case .diary: DiaryView()
        case .diaryAlbum(let id): DiaryAlbumView(albumID: id)
        case .playlists: PlaylistsView()
        case .playlist(let id): SavedPlaylistView(id: id)
        case .playlistMissing(let id): MissingView(id: id)
        case .naming: NamingSettingsView()
        case .follows: FollowsSettings()
        case .bandcamp: BandcampSettingsView()
        case .linkedAccounts: LinkedAccountsSettings()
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
