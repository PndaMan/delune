import Foundation
import Observation
#if canImport(UIKit)
    import UIKit
#endif

/// The paired server, who is signed in, and the live data every screen shares.
@MainActor
@Observable
final class AppModel {
    @OnePerLaunch static var shared = AppModel()

    enum Phase: Equatable {
        case pairing
        case signIn(URL)
        case ready
    }

    private(set) var phase: Phase
    private(set) var client: (any DeluneAPI)? = nil
    private(set) var me: Me? = nil {
        // The account's look wins over whatever this phone last used.
        didSet { if let appearance = me?.appearance { Look.shared.apply(appearance) } }
    }
    /// Soulseek's connection, for the avatar's status dot. nil until the server answers.
    private(set) var soulseek: SoulseekStatus? = nil
    /// The last topic from `/api/v1/events`, numbered so the same one twice still changes.
    /// Screens whose data lives in their own state watch it (`.onTopic`).
    private(set) var lastTopic: (seq: Int, name: String) = (0, "")
    /// Shown on the pairing screen after a session ended.
    var pairingNotice: String? = nil
    /// Shown on sign-in after a session ended, so it doesn't read as a bug.
    var signInNotice: String? = nil
    /// The pairing screen was opened from a working setup, so it can be left again.
    private var resumable = false

    let connection = ConnectionMonitor()
    let downloads = DownloadsModel()
    let inbox = InboxModel()
    let wishlist = WishlistModel()
    let hunts = HuntsModel()
    let playlists = PlaylistsModel()

    @ObservationIgnored private var reauth: Task<Bool, Never>? = nil
    @ObservationIgnored private var pollTask: Task<Void, Never>? = nil

    private init() {
        if DemoMode.isOn {
            // Fixtures, no network, and nothing saved: a real pairing on this phone stays untouched.
            client = DemoAPI()
            me = DemoFixtures.me
            phase = DemoMode.screen?.startPhase ?? .ready
            if DemoMode.screen == .signInExpired { signInNotice = "Your session ended" }
        } else if let server = Store.server {
            client = APIClient(base: server, token: Store.token)
            phase = .ready
        } else {
            phase = .pairing
        }
        connection.app = self
    }

    #if DEBUG
    /// One of its own, for a test to show a page with: the shared one stays as it was.
    init(client: any DeluneAPI, me: Me) {
        phase = .ready
        self.client = client
        self.me = me
    }
    #endif

    var permissions: Permissions? { me?.permissions }
    /// Approve requests and other people's downloads, and see everyone's.
    var canApprove: Bool { me?.permissions.approve ?? false }
    /// Change members' permissions and quotas.
    var canPeople: Bool { me?.permissions.people ?? false }
    /// Trash or tidy what's in the library.
    var canDelete: Bool { me?.permissions.delete ?? false }
    /// Server settings.
    var canSettings: Bool { me?.permissions.settings ?? false }
    /// delune's own Soulseek account: chat, rooms, uploads.
    var canSoulseek: Bool { me?.permissions.soulseek ?? false }
    /// Ask for albums someone else approves.
    var canRequest: Bool { me?.permissions.request ?? false }
    /// Explore needs searching or asking (the server checks the same).
    var canExplore: Bool { me.map { $0.permissions.search || $0.permissions.request } ?? true }
    var canDownload: Bool { me?.permissions.download ?? true }
    /// "Get best copy" needs both searching and downloading (the server checks the same).
    var canHunt: Bool { (me?.permissions.search ?? true) && canDownload }

    // MARK: Lifecycle

    /// The app came to the foreground (or launched): check the session, reconnect, refresh.
    func becameActive() {
        guard phase == .ready, let client else { return }
        connection.start()
        startPolling()
        Task {
            do {
                if let me = try await client.currentSession() {
                    self.me = me
                } else {
                    // No session for this token (expired or revoked).
                    await handleUnauthorized()
                }
            } catch {
                // Offline: keep what we had; the connection monitor retries.
            }
        }
        Task { await PushManager.shared.refreshServerStatus() }
        Task { await hunts.refresh() }
    }

    func wentToBackground() {
        WidgetPublisher.shared.publishNow()
        connection.stop()
        pollTask?.cancel()
        pollTask = nil
        PushManager.shared.scheduleFallbackIfNeeded()
    }

    // MARK: Pairing and signing in

    /// Back to the pairing screen, e.g. to switch servers from a scanned link.
    func startPairing() async {
        connection.stop()
        resumable = true
        phase = .pairing
    }

    /// Leave the pairing screen without pairing, when a server is still set up.
    var canCancelPairing: Bool { resumable && client != nil }

    func cancelPairing() {
        guard canCancelPairing else { return }
        resumable = false
        phase = .ready
        becameActive()
    }

    /// A server answered at `base`. Open-mode servers are ready at once; others need signing in.
    func paired(with base: URL) async {
        // Same server again: the token we have may still be good.
        let client = APIClient(base: base, token: Store.server == base ? Store.token : nil)
        resetData()
        pairingNotice = nil
        signInNotice = nil
        if Store.server != base {
            Store.token = nil
            Store.password = nil
        }
        Store.server = base
        self.client = client
        if let me = try? await client.currentSession() {
            // Open mode: the server lets everyone in as its admin.
            self.me = me
            phase = .ready
            Haptics.success()
            becameActive()
        } else {
            phase = .signIn(base)
        }
    }

    /// A `delune://pair` code: the server hands back a session (or, in open mode, needs none).
    func pair(with base: URL, code: String) async throws {
        let device = UIDevice.current.name
        let me = try await APIClient(base: base, token: nil).pair(code: code, device: device)
        resetData()
        pairingNotice = nil
        if Store.server != base { Store.password = nil }
        Store.server = base
        Store.username = me.username
        Store.token = me.token
        Store.pairedWithCode = me.token != nil
        client = APIClient(base: base, token: me.token)
        self.me = me
        phase = .ready
        Haptics.success()
        becameActive()
    }

    func signIn(username: String, password: String, remember: Bool) async throws {
        guard let base = Store.server else { return }
        let me = try await APIClient(base: base, token: nil).signIn(username: username, password: password)
        Store.username = username
        Store.token = me.token
        Store.password = remember ? password : nil
        Store.pairedWithCode = false
        client = APIClient(base: base, token: me.token)
        self.me = me
        signInNotice = nil
        phase = .ready
        Haptics.success()
        becameActive()
    }

    /// Whether a pasted playlist becomes a Navidrome playlist without asking.
    var autoPlaylists: Bool { me?.preferences?.autoPlaylists ?? false }

    /// Saved at once; a refusal snaps the switch back and throws why.
    func setAutoPlaylists(_ on: Bool) async throws {
        var preferences = me?.preferences ?? Preferences()
        preferences.autoPlaylists = on
        try await setPreferences(preferences)
    }

    /// Whether others here may see what you play. Off until turned on.
    var shareListening: Bool { me?.preferences?.shareListening ?? false }

    func setShareListening(_ on: Bool) async throws {
        var preferences = me?.preferences ?? Preferences()
        preferences.shareListening = on
        try await setPreferences(preferences)
    }

    /// Shows `next` at once and saves it; on failure puts the saved ones back and throws the
    /// server's reason (such as every source being off).
    func setPreferences(_ next: Preferences) async throws {
        let before = me?.preferences
        me?.preferences = next
        do {
            me?.preferences = try await api { [next] in try await $0.setPreferences(next) }
        } catch {
            me?.preferences = before
            throw error
        }
    }

    /// Change the look at once, then save it to the account; put it back if that fails.
    func setAppearance(_ next: AppearanceChoice) async throws {
        let previous = Look.shared.choice
        guard next != previous else { return }
        Look.shared.apply(next)
        me?.appearance = next
        do {
            try await api { try await $0.setAppearance(next) }
        } catch {
            Look.shared.apply(previous)
            me?.appearance = previous
            throw error
        }
    }

    /// Sign out here only; the server stays paired.
    func signOut() async {
        if DemoMode.isOn { return }
        await PushManager.shared.unregisterFromServer()
        if let client { try? await client.signOut() }
        Store.token = nil
        Store.password = nil
        resetData()
        signInNotice = nil
        if let base = Store.server {
            client = APIClient(base: base, token: nil)
            phase = Store.pairedWithCode ? .pairing : .signIn(base)
        }
    }

    /// Forget the server entirely and go back to pairing.
    func disconnect() async {
        if DemoMode.isOn { return }
        await PushManager.shared.unregisterFromServer()
        if let client, client.token != nil { try? await client.signOut() }
        Store.forget()
        client = nil
        resetData()
        phase = .pairing
    }

    /// Everything this account had on the phone goes. Internal for tests.
    func resetData() {
        connection.stop()
        pollTask?.cancel()
        resumable = false
        me = nil
        soulseek = nil
        downloads.reset()
        inbox.reset()
        wishlist.reset()
        hunts.reset()
        playlists.reset()
        ExploreModel.shared.reset()
        DiaryModel.shared.reset()
        // What was on its way, or didn't go, was this account's.
        Starts.shared.reset()
        Reports.shared.forgetWaiting()
        WidgetPublisher.shared.clear()
    }

    // MARK: Calling the server

    /// Runs `op` against the server, signing in again silently (once) if the token was refused.
    func api<T: Sendable>(_ op: @Sendable (any DeluneAPI) async throws -> T) async throws -> T {
        guard let client else { throw APIError.unauthorized }
        do {
            return try await op(client)
        } catch APIError.unauthorized {
            guard await reauthenticate(), let fresh = self.client else {
                throw APIError.unauthorized
            }
            return try await op(fresh)
        }
    }

    /// The token was refused: try the saved password, else show sign-in.
    func handleUnauthorized() async {
        if !(await reauthenticate()), phase == .ready {
            sessionEnded()
        }
    }

    private func reauthenticate() async -> Bool {
        if let reauth { return await reauth.value }
        let task = Task { () -> Bool in
            guard let base = Store.server, let username = Store.username, let password = Store.password else {
                return false
            }
            guard let me = try? await APIClient(base: base, token: nil).signIn(username: username, password: password),
                  let token = me.token
            else { return false }
            Store.token = token
            self.client = APIClient(base: base, token: token)
            self.me = me
            return true
        }
        reauth = task
        let ok = await task.value
        reauth = nil
        if !ok, phase == .ready { sessionEnded() }
        return ok
    }

    /// The token stopped working and couldn't be renewed: pair again (code path) or sign in.
    private func sessionEnded() {
        Store.token = nil
        resetData()
        guard let base = Store.server else { phase = .pairing; return }
        if Store.pairedWithCode {
            pairingNotice = "Your session ended. Make a new code on your server."
            phase = .pairing
        } else {
            // The tab and its pages stay put (Router keeps them), so signing in lands back there.
            signInNotice = "Your session ended"
            phase = .signIn(base)
        }
    }

    // MARK: Live updates

    /// A topic from `/api/v1/events`.
    func handle(topic: String) {
        lastTopic = (lastTopic.seq + 1, topic)
        switch topic {
        case "progress":
            Task { await downloads.refresh() }
            playlists.live(playlists: false)
        case "downloads":
            // A download moving on moves its request and its hunt too.
            Task { await downloads.refresh() }
            Task { await RequestsModel.shared.refresh() }
            Task { await hunts.refresh() }
            playlists.live(playlists: false)
        case "requests": Task { await RequestsModel.shared.refresh() }
        case "notifications": Task { await inbox.refresh() }
        case "wishlist": Task { await wishlist.refresh() }
        case "hunts":
            Task { await hunts.refresh() }
            // A saved playlist's missing albums follow their hunts.
            playlists.live(playlists: false)
        case "playlists": playlists.live(playlists: true)
        case "soulseek": Task { await refreshSoulseek() }
        case "session": Task { await refreshSession() }
        case "explore": Task { await ExploreModel.shared.refresh() }
        case "diary": Task { await DiaryModel.shared.refresh() }
        case "all": refreshAll()
        default: break
        }
        WidgetPublisher.shared.changed(topic)
    }

    /// What a screen that never loaded should say: its own failure, or that the server can't be
    /// reached (while offline, nothing refreshes, so the screen would otherwise wait forever).
    func loadFailure(_ error: String?) -> String? {
        error ?? (connection.showsBanner ? APIError.offline.localizedDescription : nil)
    }

    /// Everything shared, after a gap (back from the background, the stream back up).
    func refreshAll() {
        lastTopic = (lastTopic.seq + 1, "all")
        // The server can be reached again: reports that waited go now.
        Task { await Reports.shared.flush() }
        Task { await downloads.refresh() }
        Task { await inbox.refresh() }
        Task { await wishlist.refresh() }
        Task { await hunts.refresh() }
        playlists.live(playlists: true)
        Task { await refreshSoulseek() }
        Task { await RequestsModel.shared.refresh() }
        Task { await ExploreModel.shared.refresh() }
        if DiaryModel.shared.loaded { Task { await DiaryModel.shared.refresh() } }
        WidgetPublisher.shared.changed("all")
    }

    /// Who's signed in and what they may do. A session that ended shows sign-in.
    func refreshSession() async {
        guard let client else { return }
        do {
            if let me = try await client.currentSession() {
                self.me = me
            } else {
                await handleUnauthorized()
            }
        } catch APIError.unauthorized {
            await handleUnauthorized()
        } catch {
            // Offline: keep what we had.
        }
    }

    func refreshSoulseek() async {
        if let status = try? await api({ try await $0.soulseekStatus() }) { soulseek = status }
    }

    /// Polling, only while the events stream is down: fast while something downloads, slow
    /// otherwise. While the stream is live, events do the refreshing. Stops in the background.
    private func startPolling() {
        pollTask?.cancel()
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                let busy = downloads.jobs.contains(where: \.isRunning) || hunts.hunts.contains(where: \.isBusy)
                try? await Task.sleep(for: .seconds(busy ? 2 : 10))
                if Task.isCancelled || connection.state != .online || connection.streamLive { continue }
                await downloads.refresh()
                await inbox.refresh()
                await hunts.refresh()
                playlists.live(playlists: false)
            }
        }
    }
}
