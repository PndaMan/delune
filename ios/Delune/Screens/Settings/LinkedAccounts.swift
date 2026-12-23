import AuthenticationServices
import SafariServices
import SwiftUI
import UIKit
import WebKit

// Profile › Linked accounts: Last.fm, ListenBrainz and Bandcamp as flat rows, each connected
// through the service's own sign-in, each unlinked only after a confirmation (Apple Settings ›
// Apps' connected accounts). A failure shows on the row it belongs to.

/// The page, from Profile's own settings.
struct LinkedAccountsSettings: View {
    var body: some View {
        SettingsPage("Linked accounts") { LinkedAccountsSection() }
    }
}

/// The rows.
struct LinkedAccountsSection: View {
    @Environment(AppModel.self) private var app
    @State private var lastfm: LastfmAccount?
    @State private var bandcamp: BandcampAccount?

    var body: some View {
        Section {
            if app.canExplore {
                ListenBrainzRow().flatListRow()
                if lastfm?.enabled == true {
                    LastfmRow(account: $lastfm).flatListRow()
                }
            }
            NavigationLink(value: SettingsRoute.bandcamp) {
                HStack(spacing: Spacing.s) {
                    AccountMark(systemImage: "bag.fill", color: .bandcamp)
                    Text("Bandcamp").font(.plex(.rowTitle)).foregroundStyle(.ink)
                    Spacer(minLength: Spacing.xs)
                    if let bandcamp, bandcamp.linked {
                        Text(bandcamp.name ?? bandcamp.username ?? "Linked")
                            .font(.plex(.rowTitle, weight: .regular))
                            .foregroundStyle(.inkSecondary)
                            .lineLimit(1)
                    }
                }
                .padding(.vertical, Spacing.xs)
            }
            .flatListRow()
        }
        .task { lastfm = try? await app.api { try await $0.lastfm() } }
        .task { bandcamp = try? await app.api { try await $0.bandcampAccount() } }
    }
}

/// A service's initials, or a plain symbol, on its colour, the size of a row glyph. Bandcamp gets
/// a shopping bag: it publishes no terms for its logo in other apps, so delune doesn't use or
/// redraw it (the web shows the same bag).
struct AccountMark: View {
    private var content: Text
    var color: Color

    init(text: String, color: Color) {
        content = Text(text).font(.plex(.caption, weight: .semibold))
        self.color = color
    }

    init(systemImage: String, color: Color) {
        content = Text(Image(systemName: systemImage)).font(.glyph(.caption, weight: .semibold))
        self.color = color
    }

    var body: some View {
        content
            .foregroundStyle(.white)
            .frame(width: 30, height: 30)
            .background(color, in: Circle())
            .accessibilityHidden(true)
    }
}

/// Unlinking asks first, and says why on the row when it didn't go. `confirm` only runs after
/// `ask`, so a stray call can't unlink anything.
@MainActor
@Observable
final class UnlinkFlow {
    /// The confirmation is showing.
    var confirming = false
    private(set) var busy = false
    private(set) var problem: String?
    @ObservationIgnored private var asked = false

    func ask() {
        problem = nil
        asked = true
        confirming = true
    }

    /// The confirmed unlink. True when it went.
    @discardableResult
    func confirm(_ unlink: @MainActor () async throws -> Void) async -> Bool {
        guard asked else { return false }
        asked = false
        confirming = false
        busy = true
        defer { busy = false }
        do {
            try await unlink()
            Haptics.success()
            return true
        } catch {
            guard !APIError.from(error).isCancelled else { return false }
            problem = APIError.message(error)
            Haptics.error()
            return false
        }
    }
}

/// One linked account as a flat row: the mark, the service and who you are there (or why
/// something didn't go), then Connect or Unlink.
private struct LinkedRow: View {
    var mark: AccountMark
    var title: String
    var linkedAs: String?
    var problem: String?
    var busy: Bool
    /// Nil hides Connect (still loading).
    var connect: (() -> Void)?
    var unlink: () -> Void

    var body: some View {
        HStack(spacing: Spacing.s) {
            mark
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                if let problem {
                    Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).lineLimit(2)
                } else if let linkedAs {
                    Text(linkedAs).font(.plex(.footnote)).foregroundStyle(.inkSecondary).lineLimit(1)
                }
            }
            Spacer(minLength: Spacing.xs)
            if busy {
                InlineSpinner(.small)
            } else if linkedAs != nil {
                Button("Unlink", action: unlink).rowButton()
            } else if let connect {
                Button("Connect", action: connect).rowButton(prominent: true)
            }
        }
        .padding(.vertical, Spacing.xs)
    }
}

// MARK: - Last.fm

/// Connect opens last.fm's own sign-in (with Safari's cookies, so usually one tap on Allow) and
/// closes by itself once the server hears it was approved. Shown only when the server has a
/// Last.fm key: `account.enabled`.
struct LastfmRow: View {
    @Environment(AppModel.self) private var app
    @Binding var account: LastfmAccount?
    @State private var unlinking = UnlinkFlow()
    @State private var login = WebLogin()
    @State private var problem: String?
    @State private var connecting = false

    var body: some View {
        LinkedRow(
            mark: AccountMark(text: "fm", color: .lastfm), title: "Last.fm", linkedAs: account?.username,
            problem: problem ?? unlinking.problem, busy: connecting || unlinking.busy,
            connect: { Task { await connect() } }, unlink: { unlinking.ask() }
        )
        .confirmationDialog("Unlink Last.fm?", isPresented: $unlinking.confirming, titleVisibility: .visible) {
            Button("Unlink", role: .destructive) {
                Task {
                    await unlinking.confirm { account = try await app.api { try await $0.disconnectLastfm() } }
                }
            }
        }
    }

    private func connect() async {
        connecting = true
        problem = nil
        defer { connecting = false }
        do {
            let connect = try await app.api { try await $0.connectLastfm() }
            guard login.start(connect.url) else {
                problem = "Couldn't open Last.fm."
                return
            }
            await waitForApproval(connect.state)
        } catch {
            guard !APIError.from(error).isCancelled else { return }
            problem = APIError.message(error)
            Haptics.error()
        }
    }

    /// Asks the server now and then while last.fm is open, and once more after it's closed by
    /// hand (approval may have just happened).
    private func waitForApproval(_ state: String) async {
        while !Task.isCancelled {
            let open = login.isOpen
            if let linked = try? await app.api({ try await $0.finishLastfm(state) }), linked.username != nil {
                account = linked
                login.close()
                Haptics.success()
                return
            }
            guard open else { return }
            try? await Task.sleep(for: .seconds(2))
        }
    }
}

// MARK: - ListenBrainz

/// ListenBrainz signs in with a user token: Connect opens a sheet with the token page and a
/// paste field. Linked shows the account and Unlink.
struct ListenBrainzRow: View {
    @Environment(AppModel.self) private var app
    @State private var account: ListenBrainzAccount?
    @State private var loadError: String?
    @State private var asking = false
    @State private var unlinking = UnlinkFlow()

    var body: some View {
        LinkedRow(
            mark: AccountMark(text: "LB", color: .listenBrainz), title: "ListenBrainz", linkedAs: account?.username,
            problem: unlinking.problem ?? (account == nil ? loadError : nil), busy: unlinking.busy,
            connect: connectAction, unlink: { unlinking.ask() }
        )
        .confirmationDialog("Unlink ListenBrainz?", isPresented: $unlinking.confirming, titleVisibility: .visible) {
            Button("Unlink", role: .destructive) {
                Task {
                    await unlinking.confirm { account = try await app.api { try await $0.unlinkListenBrainz() } }
                }
            }
        }
        .glassSheet(isPresented: $asking, detents: [.medium, .large]) {
            ListenBrainzTokenSheet { token in
                let linked = try await app.api { try await $0.linkListenBrainz(token) }
                account = linked
            }
        }
        .task { await load() }
    }

    /// Connect once it's known there's nothing linked; Try again's job when that didn't load.
    private var connectAction: (() -> Void)? {
        if account != nil { return { asking = true } }
        if loadError != nil { return { Task { await load() } } }
        return nil
    }

    private func load() async {
        do {
            account = try await app.api { try await $0.listenBrainz() }
            loadError = nil
        } catch {
            guard !APIError.from(error).isCancelled else { return }
            loadError = APIError.message(error)
        }
    }
}

/// Where the token is, and a field to paste it into.
private struct ListenBrainzTokenSheet: View {
    var link: @MainActor (String) async throws -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var token = ""
    @State private var showingPage = false
    @State private var working = false
    @State private var problem: String?

    static let tokenPage = URL(string: "https://listenbrainz.org/settings/")!

    private var trimmed: String { token.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            List {
                SheetTitle("ListenBrainz").titleRow()
                Button { showingPage = true } label: {
                    SettingsLabel(title: "Copy your user token", systemImage: "safari", tint: .brand)
                }
                .buttonStyle(.plain)
                .flatListRow()
                HStack(spacing: Spacing.s) {
                    SecureField("User token", text: $token)
                        .font(.plex(.body))
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .onSubmit { Task { await submit() } }
                    Button {
                        if let pasted = UIPasteboard.general.string { token = pasted }
                    } label: {
                        Image(systemName: "doc.on.clipboard")
                    }
                    .buttonStyle(.glass)
                    .buttonBorderShape(.circle)
                    .accessibilityLabel("Paste")
                }
                .padding(.vertical, Spacing.xs)
                .flatListRow()
                if let problem {
                    SaveErrorRow(message: problem).flatListRow()
                }
                StickyActionButton(title: "Link", isEnabled: !trimmed.isEmpty && !working, isWorking: working) {
                    Task { await submit() }
                }
                .padding(.top, Spacing.s)
                .titleRow()
            }
            .flatList()
            .sheetBar("ListenBrainz")
        }
        .sheet(isPresented: $showingPage) {
            SafariSheet(url: Self.tokenPage).ignoresSafeArea()
        }
    }

    private func submit() async {
        let value = trimmed
        guard !value.isEmpty, !working else { return }
        working = true
        problem = nil
        defer { working = false }
        do {
            try await link(value)
            token = ""
            Haptics.success()
            dismiss()
        } catch {
            guard !APIError.from(error).isCancelled else { return }
            problem = APIError.message(error)
            Haptics.error()
        }
    }
}

/// A web page in the app (SFSafariViewController), for pages with nothing to hand back.
struct SafariSheet: UIViewControllerRepresentable {
    let url: URL

    func makeUIViewController(context: Context) -> SFSafariViewController { SFSafariViewController(url: url) }

    func updateUIViewController(_ controller: SFSafariViewController, context: Context) {}
}

// MARK: - Web sign-in

/// A service's sign-in page in the system's web sign-in sheet (ASWebAuthenticationSession), with
/// Safari's cookies so someone already signed in only approves. delune hears the outcome from its
/// server, so `close` ends the sheet once the server says it worked.
@MainActor
@Observable
final class WebLogin: NSObject {
    private(set) var isOpen = false
    @ObservationIgnored private var session: ASWebAuthenticationSession?
    /// Which sheet is the current one, so an old one closing late can't end a new one.
    @ObservationIgnored private var attempt = 0

    /// Opens `url`. False when the sheet couldn't be shown.
    func start(_ url: URL) -> Bool {
        close()
        attempt += 1
        let this = attempt
        // The callback is never called: the server is told, not the app.
        let session = ASWebAuthenticationSession(url: url, callback: .customScheme("delune")) { [weak self] _, _ in
            Task { @MainActor [weak self] in
                guard let self, self.attempt == this else { return }
                self.ended()
            }
        }
        session.presentationContextProvider = self
        session.prefersEphemeralWebBrowserSession = false
        self.session = session
        isOpen = session.start()
        return isOpen
    }

    func close() {
        session?.cancel()
        ended()
    }

    private func ended() {
        session = nil
        isOpen = false
    }
}

extension WebLogin: ASWebAuthenticationPresentationContextProviding {
    nonisolated func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated {
            UIApplication.shared.connectedScenes
                .compactMap { $0 as? UIWindowScene }
                .flatMap(\.windows)
                .first(where: \.isKeyWindow) ?? ASPresentationAnchor()
        }
    }
}

// MARK: - Bandcamp sign-in

/// Bandcamp has no sign-in for other apps, so delune shows bandcamp.com's own sign-in page and
/// hands the session cookie it sets (`identity`) to your server, which is all the cookie field
/// used to take. The page keeps nothing: its cookies live in memory and go with the sheet.
struct BandcampLoginSheet: View {
    var found: @MainActor (String) -> Void

    var body: some View {
        NavigationStack {
            BandcampLoginWeb(found: found)
                .ignoresSafeArea(edges: .bottom)
                .sheetBar("Bandcamp")
        }
    }
}

private struct BandcampLoginWeb: UIViewRepresentable {
    var found: @MainActor (String) -> Void

    static let login = URL(string: "https://bandcamp.com/login")!

    func makeCoordinator() -> BandcampCookieWatch { BandcampCookieWatch(found: found) }

    func makeUIView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        // In memory only: nothing of the sign-in stays on the phone.
        configuration.websiteDataStore = .nonPersistent()
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.isOpaque = false
        context.coordinator.view = view
        configuration.websiteDataStore.httpCookieStore.add(context.coordinator)
        view.load(URLRequest(url: Self.login))
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {}

    static func dismantleUIView(_ view: WKWebView, coordinator: BandcampCookieWatch) {
        view.configuration.websiteDataStore.httpCookieStore.remove(coordinator)
        view.stopLoading()
    }
}

/// Watches the sign-in page's cookies for a signed-in Bandcamp session.
@MainActor
final class BandcampCookieWatch: NSObject, @preconcurrency WKHTTPCookieStoreObserver {
    let found: @MainActor (String) -> Void
    weak var view: WKWebView?
    private var sent = false

    init(found: @escaping @MainActor (String) -> Void) {
        self.found = found
    }

    func cookiesDidChange(in cookieStore: WKHTTPCookieStore) {
        cookieStore.getAllCookies { [weak self] cookies in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.check(cookies)
            }
        }
    }

    private func check(_ cookies: [HTTPCookie]) {
        guard !sent, let identity = Self.identity(in: cookies, signedIn: Self.signedIn(cookies, at: view?.url)) else { return }
        sent = true
        found(identity)
    }

    /// The `identity` cookie once Bandcamp says you're signed in.
    nonisolated static func identity(in cookies: [HTTPCookie], signedIn: Bool) -> String? {
        guard signedIn else { return nil }
        return cookies.first { $0.name == "identity" && $0.domain.hasSuffix("bandcamp.com") && !$0.value.isEmpty }?.value
    }

    /// Bandcamp marks a signed-in page with `js_logged_in=1`; leaving the sign-in page says the same.
    nonisolated static func signedIn(_ cookies: [HTTPCookie], at url: URL?) -> Bool {
        if cookies.contains(where: { $0.name == "js_logged_in" && $0.value == "1" }) { return true }
        guard let url, url.host()?.hasSuffix("bandcamp.com") == true else { return false }
        return !url.path().hasPrefix("/login")
    }
}
