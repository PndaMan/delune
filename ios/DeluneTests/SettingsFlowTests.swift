import Foundation
#if canImport(SwiftUI)
    import SwiftUI
#endif
import Testing

@testable import Delune

// iOS flow fixes for Settings, Soulseek, People, linked accounts and messages (audit C).

private func me(_ permissions: Permissions, admin: Bool = false, mode: AuthMode = .navidrome) -> Me {
    Me(username: "sam", admin: admin, permissions: permissions, role: nil, canImport: false, mode: mode,
       avatar: nil, token: nil)
}

// MARK: - Permission gates

@Suite struct SettingsGateTests {
    @Test func pagesFollowTheSamePermissionsAsProfilesRows() {
        let listener = me(Permissions(request: true))
        let soulseekOnly = me(Permissions(search: true, download: true, soulseek: true))
        let manager = me(Permissions(search: true, download: true, request: true, approve: true, delete: true, people: true))
        let admin = me(.all, admin: true)

        #expect(!SettingsRoute.people.allowed(for: listener), "a member opening /settings/people lands on Profile")
        #expect(!SettingsRoute.person("ada").allowed(for: listener))
        #expect(SettingsRoute.people.allowed(for: manager))
        #expect(!SettingsRoute.sharing.allowed(for: soulseekOnly), "sharing is a server setting")
        #expect(!SettingsRoute.connections.allowed(for: manager))
        #expect(SettingsRoute.libraryHub.allowed(for: manager))
        #expect(!SettingsRoute.libraryHub.allowed(for: soulseekOnly))
        #expect(!SettingsRoute.follows.allowed(for: listener))
        for route: SettingsRoute in [.account, .notifications, .appearance, .bandcamp, .diary, .playlists, .unplayed, .server] {
            #expect(route.allowed(for: listener), "everyone's own pages stay open")
        }
        for route: SettingsRoute in [.health, .services, .sources, .sharing, .transfers, .automation, .library, .people] {
            #expect(route.allowed(for: admin))
        }
        #expect(SettingsRoute.people.allowed(for: nil), "before sign-in finishes the page itself asks")
        #expect(!SettingsRoute.devices.allowed(for: me(.all, admin: true, mode: .open)))
    }

    @MainActor @Test func aSettingsLinkStillOpensProfile() {
        let router = Router()
        router.open(link: "/settings/people")
        #expect(router.sheet == .profile)
    }

    @Test func servicesRowsOpenWhereTheyreSetUp() {
        func row(_ id: String) -> ServiceStatus { ServiceStatus(id: id, name: id, state: .notSetUp) }
        #expect(row("navidrome").settingsRoute == .connections)
        #expect(row("soulseek").settingsRoute == .connections)
        #expect(row("lastfm").settingsRoute == .linkedAccounts)
        #expect(row("listenbrainz").settingsRoute == .linkedAccounts)
        #expect(row("bandcamp").settingsRoute == .bandcamp)
        #expect(row("ntfy").settingsRoute == .notifications)
        #expect(row("external").settingsRoute == .sources)
        #expect(row("musicbrainz").settingsRoute == nil, "nothing to set: no way in")
        #expect(row("deezer").settingsRoute == nil)
    }

    #if canImport(SwiftUI)
    @MainActor @Test func refusalsGetNoTryAgain() {
        typealias Load = SettingsLoad<Int, EmptyView>
        let retry = {}
        #expect(Load.retrying(.server(status: 403, code: "not-allowed", message: ""), retry) == nil)
        #expect(Load.retrying(.server(status: 404, code: APIError.outdatedServer, message: ""), retry) == nil)
        #expect(Load.retrying(.server(status: 409, code: "busy", message: ""), retry) == nil)
        #expect(Load.retrying(.offline, retry) != nil)
        #expect(Load.retrying(.server(status: 503, code: "http", message: ""), retry) != nil)
    }
    #endif
}

// MARK: - Outline

@Suite struct SettingsOutlineTests {
    private func outline(_ me: Me?) -> [String] { SettingsOutline.groups(for: me).map(\.title) }
    private func routes(_ me: Me?) -> [SettingsRoute] { SettingsOutline.groups(for: me).flatMap { $0.rows.map(\.route) } }

    @Test func adminsSeeEverySectionInOrder() {
        let admin = me(.all, admin: true)
        #expect(outline(admin) == ["You", "Getting music", "Library", "Soulseek", "Server", "About"])
        let rows = SettingsOutline.groups(for: admin).map { "\($0.title): " + $0.rows.map(\.title).joined(separator: ", ") }
        #expect(rows == [
            "You: Account, Linked accounts, Notifications, Appearance, Devices",
            "Getting music: Integrations, Other sources, Automation",
            "Library: Library, Imports",
            "Soulseek: Sharing, Downloads",
            "Server: People, Connections, Services, Health",
            "About: Server",
        ])
    }

    @Test func noPageIsInTwoPlaces() {
        for person in [me(.all, admin: true), me(Permissions(request: true)), me(Permissions(approve: true, delete: true, people: true))] {
            let all = routes(person)
            #expect(Set(all).count == all.count)
        }
    }

    @Test func membersSeeOnlyTheirOwnAndAbout() {
        let member = me(Permissions(search: true, download: true, request: true))
        #expect(outline(member) == ["You", "About"])
        #expect(routes(member).contains(.unplayed), "Never played sits with their own settings")
        for route: SettingsRoute in [.sources, .automation, .libraryHub, .library, .sharing, .transfers, .people, .connections,
                                     .services, .health] {
            #expect(!routes(member).contains(route))
            #expect(!route.allowed(for: member), "a link can't open what the list hides")
        }
        #expect(outline(nil) == ["You", "About"], "before sign-in finishes, nothing an admin runs")
    }

    @Test func managersSeeWhatTheirPermissionsAllow() {
        let manager = me(Permissions(search: true, download: true, request: true, approve: true, delete: true, people: true))
        #expect(outline(manager) == ["You", "Library", "Server", "About"])
        #expect(routes(manager).contains(.libraryHub))
        #expect(!routes(manager).contains(.library), "imports are server settings")
        #expect(routes(manager).contains(.people))
        #expect(!routes(manager).contains(.connections))
        #expect(!routes(manager).contains(.unplayed), "they find Never played in Library")
    }

    @Test func movedPagesOpenFromWhereTheyLiveNow() {
        #expect(SettingsRoute.bandcamp.stack == [.linkedAccounts, .bandcamp])
        #expect(Destination.from(link: "/settings/linked-accounts") == .settingsSection(.linkedAccounts))
        #expect(Destination.from(link: "/settings/bandcamp") == .settingsSection(.bandcamp))
        #expect(Destination.from(link: "/settings/imports") == .settingsSection(.library))
        #expect(Destination.from(link: "/settings/tidy") == .settingsSection(.libraryHub))
    }
}

// MARK: - Your own downloader

@Suite struct ExternalDraftTests {
    private let saved = ExternalSource(
        enabled: true, program: "yt-dlp", arguments: ["{url}", "-o", "{output}/%(title)s.%(ext)s"], mode: "command",
        checkArguments: ["--version"], webhookUrl: "", secretSet: true, name: "yt-dlp", customName: nil, fallback: false,
        fallbackPerDay: 5)

    @Test func aProgramAndArgumentsSaveOnlyTogether() {
        var draft = ExternalDraft(saved)
        #expect(draft.saveable)
        draft.arguments = "{url}"
        #expect(!draft.saveable, "no {output}: the server would refuse it, so nothing is sent")
        #expect(draft.problem == "One argument has to contain {output}, the folder to write to.")
        draft.arguments = "-o\n{output}"
        #expect(draft.problem == "One argument has to contain {url}.")
        draft.arguments = "{url}\n{output}"
        draft.program = "  "
        #expect(draft.problem == "Name the program delune should run.")
        draft.program = "gallery-dl"
        #expect(draft.saveable)
    }

    @Test func turningItOnWaitsForWhatItNeeds() {
        var draft = ExternalDraft()
        #expect(draft.saveable, "off always saves")
        draft.enabled = true
        #expect(!draft.saveable)
        draft.mode = "webhook"
        #expect(draft.problem == "Give the webhook's address.")
        draft.webhook = "https://hook.example.com/in"
        #expect(draft.saveable)
    }

    @Test func theSecretIsNeverSentOrShownWithAnEdit() throws {
        let draft = ExternalDraft(saved)
        #expect(draft.update.secret == nil, "every live save keeps the saved secret")
        #expect(draft.update(secret: "s3cret").secret == "s3cret", "only the secret's own submit sends one")
        // Nothing the server sends back holds it, so there's nothing to echo.
        let json = String(data: try JSONEncoder().encode(draft.update), encoding: .utf8) ?? ""
        #expect(!json.contains("s3cret"))
        #expect(ExternalDraft(saved) == draft, "the draft has no secret field to fill in")
    }

    @Test func savedArgumentsReadBackTheSame() {
        let draft = ExternalDraft(saved)
        #expect(draft.update.arguments == saved.arguments)
        #expect(draft.update.checkArguments == ["--version"])
        #expect(ExternalDraft.words(" a \n\n b ", "\n") == ["a", "b"])
    }
}

// MARK: - Messages

@Suite struct OutboxTests {
    @Test func aLineShowsAtOnceAndSettlesWhenTheServerHasIt() {
        var outbox = Outbox()
        let id = outbox.add("hello", at: 100)
        #expect(id < 0)
        #expect(outbox.state(id) == .sending)
        let shown = outbox.messages(from: "moonlit")
        let texts = shown.map { $0.text }
        let ours = shown.allSatisfy { $0.outgoing }
        #expect(texts == ["hello"])
        #expect(ours)
        outbox.sent(id)
        outbox.settle(with: [])
        #expect(outbox.state(id) == .sent, "stays until the thread has it, so it never blinks out")
        outbox.settle(with: [ChatMessage(id: 7, at: 101, from: "moonlit", text: "hello", outgoing: true)])
        #expect(outbox.items.isEmpty)
    }

    @Test func aFailedLineSaysWhyAndSendsAgainOnATap() {
        var outbox = Outbox()
        let id = outbox.add("hello", at: 100)
        outbox.failed(id, "Can't reach your server.")
        #expect(outbox.state(id) == .failed("Can't reach your server."))
        outbox.settle(with: [ChatMessage(id: 7, at: 101, from: "moonlit", text: "hello", outgoing: true)])
        #expect(outbox.items.count == 1, "a failed line isn't taken for a sent one")
        #expect(outbox.resend(id) == "hello")
        #expect(outbox.state(id) == .sending)
        #expect(outbox.resend(id) == nil, "only a failed line sends again")
        outbox.discard(id)
        #expect(outbox.items.isEmpty)
    }

    @Test func twoSameLinesNeedTwoFromTheServer() {
        var outbox = Outbox()
        let a = outbox.add("ok", at: 100)
        let b = outbox.add("ok", at: 101)
        outbox.sent(a)
        outbox.sent(b)
        outbox.settle(with: [ChatMessage(id: 1, at: 100, from: "me", text: "ok", outgoing: true)])
        let left = outbox.items.map { $0.id }
        #expect(left == [b])
        #expect(a != b)
    }

    @Test func outgoingLinesLayOutAsOurs() {
        var outbox = Outbox()
        _ = outbox.add("hi", at: 10)
        let lines = ChatLayout.lines([ChatMessage(id: 1, at: 0, from: "lowtide", text: "yo", outgoing: false)]
            + outbox.messages(from: "moonlit"), me: "moonlit")
        #expect(lines.last?.mine == true)
    }
}

// MARK: - Linked accounts

@MainActor @Suite struct UnlinkTests {
    @Test func unlinkingNeedsTheConfirmation() async {
        let flow = UnlinkFlow()
        var calls = 0
        let unlinked = await flow.confirm { calls += 1 }
        #expect(!unlinked)
        #expect(calls == 0, "nothing unlinks without asking first")
        flow.ask()
        #expect(flow.confirming)
        let first = await flow.confirm { calls += 1 }
        #expect(first)
        #expect(calls == 1)
        #expect(!flow.confirming)
        let again = await flow.confirm { calls += 1 }
        #expect(!again, "one confirmation, one unlink")
        #expect(calls == 1)
    }

    @Test func aFailedUnlinkSaysWhy() async {
        let flow = UnlinkFlow()
        flow.ask()
        let unlinked = await flow.confirm { throw APIError.offline }
        #expect(!unlinked)
        #expect(flow.problem == "Can't reach your server.")
        flow.ask()
        #expect(flow.problem == nil, "asking again clears it")
    }

    #if canImport(WebKit)
    @Test func bandcampSignInHandsOverOnlyASignedInSession() throws {
        func cookie(_ name: String, _ value: String) throws -> HTTPCookie {
            try #require(HTTPCookie(properties: [.name: name, .value: value, .domain: ".bandcamp.com", .path: "/"]))
        }
        let identity = try cookie("identity", "7%09abc")
        let loggedIn = try cookie("js_logged_in", "1")
        let visitor = try cookie("client_id", "x")
        let loginPage = URL(string: "https://bandcamp.com/login")
        let fanPage = URL(string: "https://bandcamp.com/sam")
        #expect(!BandcampCookieWatch.signedIn([identity], at: loginPage), "still on the sign-in page")
        #expect(BandcampCookieWatch.signedIn([identity], at: fanPage))
        #expect(BandcampCookieWatch.signedIn([identity, loggedIn], at: loginPage))
        #expect(BandcampCookieWatch.identity(in: [identity], signedIn: false) == nil)
        #expect(BandcampCookieWatch.identity(in: [identity], signedIn: true) == "7%09abc")
        #expect(BandcampCookieWatch.identity(in: [visitor], signedIn: true) == nil)
    }
    #endif
}

// MARK: - Connections

@Suite struct ConnectionsEditTests {
    private static let json = #"""
    {"needed":false,"library_dir":"/srv/music","soulseek_username":"moonlit","soulseek_port":2234,
     "navidrome_url":"http://navidrome:4533","navidrome_username":"aidan",
     "locked":{"library":false,"soulseek":true,"navidrome":false},
     "config_path":"/etc/delune/config.toml","can_restart":true}
    """#

    private func saved() throws -> ServerSetup {
        try APIClient.decoder.decode(ServerSetup.self, from: Data(Self.json.utf8))
    }

    private func encoded(_ request: SetupRequest) throws -> String {
        String(data: try APIClient.encoder.encode(request), encoding: .utf8) ?? ""
    }

    @Test func theDraftNeverCarriesAnUnsavedPassword() throws {
        let setup = try saved()
        #expect(setup.locked?.soulseek == true)
        #expect(setup.canRestart == true)
        var draft = ConnectionDraft(setup)
        #expect(draft.navidromePassword.isEmpty && draft.soulseekPassword.isEmpty, "the server never sends one back")
        #expect(draft.hasSavedPassword(.navidrome, in: setup), "shown as Saved")
        #expect(!draft.changed(.navidrome, from: setup))

        draft.navidromePassword = "hunter2"
        draft.soulseekPassword = "s3cret"
        #expect(draft.changed(.navidrome, from: setup))
        // Each part goes on its own: another part's password never rides along.
        let library = try encoded(draft.request(.library))
        #expect(!library.contains("hunter2") && !library.contains("s3cret"))
        #expect(library.contains("library_dir"))
        let navidrome = try encoded(draft.request(.navidrome))
        #expect(navidrome.contains("hunter2") && !navidrome.contains("s3cret"))

        // A different account doesn't get the saved password.
        draft.navidromeUsername = "sam"
        #expect(!draft.hasSavedPassword(.navidrome, in: setup))

        draft.reset(.navidrome, to: setup)
        #expect(draft.navidromePassword.isEmpty)
        #expect(draft.navidromeUsername == "aidan")
        #expect(draft.soulseekPassword == "s3cret", "only the reset part changes")
    }

    @Test func obviousMistakesAreCaughtBeforeSending() throws {
        let setup = try saved()
        var draft = ConnectionDraft(setup)
        draft.libraryDir = "music"
        #expect(draft.problem(.library, saved: setup) == "Use the full path to the folder, starting with /.")
        draft.libraryDir = ""
        #expect(draft.problem(.library, saved: setup) == nil, "blank disconnects it, as on the web")
        draft.soulseekPort = "80"
        #expect(draft.problem(.soulseek, saved: setup) == "Pick a port from 1024 to 65535.")
        draft.soulseekPort = "50300"
        #expect(draft.problem(.soulseek, saved: setup) == nil, "the saved password stays for the same account")
        draft.soulseekUsername = "someone"
        #expect(draft.problem(.soulseek, saved: setup) == "Enter the Soulseek password.")
        draft.navidromeUrl = "navidrome"
        #expect(draft.problem(.navidrome, saved: setup) != nil)
    }

    @MainActor @Test func aRefusalSnapsBackWithTheServersReason() async throws {
        let setup = try saved()
        let editor = ConnectionsEditor()
        editor.show(setup)
        editor.draft.navidromeUrl = "http://elsewhere:4533"
        editor.draft.navidromePassword = "hunter2"

        // The server's 422 carries its checks; the failing one's message is the reason.
        let body = Data(#"{"library":null,"soulseek":null,"navidrome":{"ok":false,"message":"Couldn't sign in to Navidrome: 401."}}"#.utf8)
        let refusal = APIClient.failure(status: 422, data: body)
        let check = await editor.save(.navidrome) { _ in throw refusal }

        #expect(check == nil)
        #expect(editor.draft == ConnectionDraft(setup), "back as saved, and the typed password is gone")
        #expect(editor.refused[.navidrome] == "Couldn't sign in to Navidrome: 401.")
        #expect(editor.saving == nil)
    }

    @MainActor @Test func aSaveDropsThePasswordAndSaysWhetherItRestarts() async throws {
        let setup = try saved()
        let editor = ConnectionsEditor()
        editor.show(setup)
        editor.draft.soulseekPort = "50300"
        var sent: SetupRequest?
        let check = await editor.save(.soulseek) { request in
            sent = request
            return SetupCheck()
        }
        #expect(sent?.soulseek?.password == "", "blank keeps the saved password on the server")
        #expect(sent?.soulseek?.port == 50300)
        #expect(check?.restarts == false, "a port alone applies live")

        editor.draft.navidromePassword = "hunter2"
        let restart = await editor.save(.navidrome) { _ in
            SetupCheck(navidrome: .init(ok: true, message: "Signed in to Navidrome as an admin."))
        }
        #expect(restart?.restarts == true)
        #expect(editor.draft.navidromePassword.isEmpty)
    }

    @MainActor @Test func restartWaitsForTheServerToGoAndComeBack() async {
        var answers = [true, false, false, true]
        var asked = 0
        let back = await ConnectionsEditor.waitForRestart {
            asked += 1
            return answers.isEmpty ? true : answers.removeFirst()
        }
        #expect(back)
        #expect(asked == 4)
    }

    @MainActor @Test func anOlderServerLinksToItsVersion() {
        #expect(APIError.isOutdatedLine(APIClient.failure(status: 404, data: Data()).localizedDescription))
        #if canImport(SwiftUI)
        #expect(APIError.isOutdatedLine(ErrorState.title(APIError.outdatedLine)))
        #endif
        #expect(!APIError.isOutdatedLine("Can't reach your server."))
    }
}
