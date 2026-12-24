import Foundation
import Observation

enum ConnectionPart: Hashable, CaseIterable, Sendable {
    case library, navidrome, soulseek
}

/// What's typed on the page. Built from what the server reports, so a password is only ever one
/// typed here and not sent yet.
struct ConnectionDraft: Equatable {
    var libraryDir = ""
    var navidromeUrl = ""
    var navidromeUsername = ""
    var navidromePassword = ""
    var soulseekUsername = ""
    var soulseekPassword = ""
    var soulseekPort = ""

    init() {}

    init(_ setup: ServerSetup) {
        libraryDir = setup.libraryDir ?? ""
        navidromeUrl = setup.navidromeUrl ?? ""
        navidromeUsername = setup.navidromeUsername ?? ""
        soulseekUsername = setup.soulseekUsername ?? ""
        soulseekPort = setup.soulseekPort.map(String.init) ?? ""
    }

    private static func trim(_ text: String) -> String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    func changed(_ part: ConnectionPart, from saved: ServerSetup) -> Bool {
        let was = ConnectionDraft(saved)
        switch part {
        case .library:
            return Self.trim(libraryDir) != was.libraryDir
        case .navidrome:
            return Self.trim(navidromeUrl) != was.navidromeUrl || Self.trim(navidromeUsername) != was.navidromeUsername
                || !navidromePassword.isEmpty
        case .soulseek:
            return Self.trim(soulseekUsername) != was.soulseekUsername || Self.trim(soulseekPort) != was.soulseekPort
                || !soulseekPassword.isEmpty
        }
    }

    /// One part back as saved, without the password typed for it.
    mutating func reset(_ part: ConnectionPart, to saved: ServerSetup) {
        let was = ConnectionDraft(saved)
        switch part {
        case .library:
            libraryDir = was.libraryDir
        case .navidrome:
            navidromeUrl = was.navidromeUrl
            navidromeUsername = was.navidromeUsername
            navidromePassword = ""
        case .soulseek:
            soulseekUsername = was.soulseekUsername
            soulseekPort = was.soulseekPort
            soulseekPassword = ""
        }
    }

    /// The server keeps a password for the account it has saved; "Saved" says so.
    func hasSavedPassword(_ part: ConnectionPart, in saved: ServerSetup) -> Bool {
        switch part {
        case .library: false
        case .navidrome: saved.navidromeUsername.map { !$0.isEmpty && $0 == Self.trim(navidromeUsername) } ?? false
        case .soulseek: saved.soulseekUsername.map { !$0.isEmpty && $0 == Self.trim(soulseekUsername) } ?? false
        }
    }

    /// What the server would refuse anyway, caught before sending (in its words where it has them).
    /// A blank folder, address or Soulseek name disconnects that part, as on the web.
    func problem(_ part: ConnectionPart, saved: ServerSetup) -> String? {
        switch part {
        case .library:
            let dir = Self.trim(libraryDir)
            return dir.isEmpty || dir.hasPrefix("/") ? nil : "Use the full path to the folder, starting with /."
        case .navidrome:
            let address = Self.trim(navidromeUrl)
            guard !address.isEmpty else { return nil }
            guard let url = URL(string: address), ["http", "https"].contains(url.scheme?.lowercased() ?? ""),
                  url.host() != nil
            else { return "Use an address like http://localhost:4533." }
            if Self.trim(navidromeUsername).isEmpty { return "Enter the Navidrome admin username." }
            if navidromePassword.isEmpty, !hasSavedPassword(.navidrome, in: saved) { return "Enter the Navidrome password." }
            return nil
        case .soulseek:
            guard !Self.trim(soulseekUsername).isEmpty else { return nil }
            let port = Self.trim(soulseekPort)
            if !port.isEmpty, Int(port).map({ !(1024...65535).contains($0) }) ?? true {
                return "Pick a port from 1024 to 65535."
            }
            if soulseekPassword.isEmpty, !hasSavedPassword(.soulseek, in: saved) { return "Enter the Soulseek password." }
            return nil
        }
    }

    /// Only the one part, so a password typed for another never goes with it.
    func request(_ part: ConnectionPart) -> SetupRequest {
        switch part {
        case .library:
            SetupRequest(libraryDir: Self.trim(libraryDir))
        case .navidrome:
            SetupRequest(navidrome: NavidromeAccount(
                url: Self.trim(navidromeUrl), username: Self.trim(navidromeUsername), password: navidromePassword))
        case .soulseek:
            SetupRequest(soulseek: SoulseekAccount(
                username: Self.trim(soulseekUsername), password: soulseekPassword, port: Int(Self.trim(soulseekPort))))
        }
    }
}

/// The page's state: what's saved, what's typed, and how the last save went.
@MainActor
@Observable
final class ConnectionsEditor {
    private(set) var saved: ServerSetup?
    var draft = ConnectionDraft()
    private(set) var saving: ConnectionPart?
    /// Why a part didn't save, under that part.
    private(set) var refused: [ConnectionPart: String] = [:]
    /// delune is restarting to apply a save.
    var restarting = false

    func show(_ setup: ServerSetup) {
        saved = setup
        draft = ConnectionDraft(setup)
    }

    func locked(_ part: ConnectionPart) -> Bool {
        switch part {
        case .library: saved?.locked?.library ?? false
        case .navidrome: saved?.locked?.navidrome ?? false
        case .soulseek: saved?.locked?.soulseek ?? false
        }
    }

    func changed(_ part: ConnectionPart) -> Bool {
        guard let saved else { return false }
        return draft.changed(part, from: saved)
    }

    func clearRefusal(_ part: ConnectionPart) { refused[part] = nil }

    func refuse(_ part: ConnectionPart, _ why: String) { refused[part] = why }

    /// Sends one part. A refusal puts it back as saved with the server's reason; either way the
    /// password typed for it is dropped. The check that came back, or nil when it didn't go.
    func save(_ part: ConnectionPart, send: @MainActor (SetupRequest) async throws -> SetupCheck) async -> SetupCheck? {
        guard let saved, saving == nil, !restarting else { return nil }
        refused[part] = nil
        if let why = draft.problem(part, saved: saved) {
            refused[part] = why
            return nil
        }
        saving = part
        defer { saving = nil }
        do {
            let check = try await send(draft.request(part))
            switch part {
            case .library: break
            case .navidrome: draft.navidromePassword = ""
            case .soulseek: draft.soulseekPassword = ""
            }
            return check
        } catch {
            draft.reset(part, to: saved)
            if !APIError.from(error).isCancelled { refused[part] = APIError.message(error) }
            return nil
        }
    }

    /// After a save that restarts delune: true once it has gone and come back (or never went
    /// within a few seconds), false if it isn't back in a minute and a half. `ping` asks once.
    static func waitForRestart(ping: @MainActor () async -> Bool) async -> Bool {
        let clock = ContinuousClock()
        let start = clock.now
        var wentAway = false
        while !Task.isCancelled, clock.now - start < .seconds(90) {
            if await ping() {
                if wentAway || clock.now - start > .seconds(3) { return true }
            } else {
                wentAway = true
            }
            try? await Task.sleep(for: .milliseconds(250))
        }
        return false
    }
}
