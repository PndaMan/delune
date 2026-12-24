import SwiftUI

// Settings › Server › Connections (web: components/connections-form.tsx, `PUT /api/v1/setup`).
// One row each for the music folder, Navidrome and Soulseek. Opened, a row edits that connection;
// Save sends it and the server checks it first. Passwords are typed, sent with Save and gone: the
// server never sends one back, so "Saved" stands for one it has. Saving restarts delune, except a
// change to the Soulseek port alone, which applies live.

struct ConnectionSettings: View {
    @Environment(AppModel.self) private var app
    @State private var editor = ConnectionsEditor()
    @State private var open: ConnectionPart?
    @State private var mapping: PortMappingInfo?
    @State private var error: String?

    var body: some View {
        SettingsPage("Connections") {
            SettingsLoad(value: editor.saved, error: error, retry: { Task { await load() } }) { setup in
                part(.library, setup)
                part(.navidrome, setup)
                part(.soulseek, setup)

                if let status = app.soulseek, status.state == .online {
                    Section {
                        portRows(status)
                        if let ip = status.publicIp { SettingsValue(title: "Seen at", value: ip).flatListRow() }
                    } header: {
                        SettingsHeader("Being found")
                    }
                }
            }
        }
        .task { await load() }
    }

    private func load() async {
        do {
            let setup = try await app.api { try await $0.serverSetup() }
            editor.show(setup)
            error = nil
            mapping = try? await app.api { try await $0.portMapping() }
            await app.refreshSoulseek()
        } catch {
            self.error = APIError.message(error)
        }
    }

    // MARK: Rows

    @ViewBuilder
    private func part(_ part: ConnectionPart, _ setup: ServerSetup) -> some View {
        let locked = editor.locked(part)
        Button {
            guard !locked else { return }
            withAnimation(.smooth) { open = open == part ? nil : part }
        } label: {
            summaryRow(part, setup, locked: locked)
        }
        .buttonStyle(.plain)
        .disabled(locked)
        .accessibilityHint(locked ? "Set on the server" : "")
        .flatListRow()

        if open == part, !locked {
            fields(part, setup)
            if editor.restarting {
                HStack(spacing: Spacing.s) {
                    InlineSpinner(.small)
                    Text("Applying, reconnecting when delune is back")
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkSecondary)
                }
                .padding(.vertical, Spacing.s)
                .flatListRow()
            } else {
                if let why = editor.refused[part] {
                    SaveErrorRow(message: why).flatListRow()
                }
                if editor.changed(part) {
                    HStack {
                        Spacer(minLength: 0)
                        Button { save(part) } label: {
                            HStack(spacing: Spacing.xs) {
                                if editor.saving == part { InlineSpinner(.small) }
                                Text("Save")
                            }
                        }
                        .rowButton(prominent: true)
                        .disabled(editor.saving != nil || setup.canRestart == false)
                    }
                    .padding(.vertical, Spacing.s)
                    .flatListRow()
                }
            }
        }
    }

    private func summaryRow(_ part: ConnectionPart, _ setup: ServerSetup, locked: Bool) -> some View {
        let (title, icon, value, ok): (String, String, String, Bool) = switch part {
        case .library:
            ("Music folder", "folder", setup.libraryDir ?? "Not set", setup.libraryDir != nil)
        case .navidrome:
            ("Navidrome", "server.rack",
             setup.navidromeUrl.map { url in
                 [URL(string: url)?.host() ?? url, setup.navidromeUsername].compactMap { $0 }.joined(separator: ", ")
             } ?? "Not connected",
             setup.navidromeUrl != nil)
        case .soulseek:
            ("Soulseek", "water.waves",
             setup.soulseekUsername.map { name in setup.soulseekPort.map { "\(name), port \($0)" } ?? name } ?? "Not signed in",
             app.soulseek?.state == .online)
        }
        return HStack(spacing: Spacing.s) {
            Image(systemName: icon)
                .font(.glyph(.headline))
                .foregroundStyle(.inkSecondary)
                .frame(width: 26)
                .overlay(alignment: .bottomTrailing) {
                    Circle()
                        .fill(ok ? Color.statusGood : .inkTertiary)
                        .frame(width: 8, height: 8)
                        .overlay(Circle().stroke(.ground, lineWidth: 2))
                        .offset(x: 2, y: 2)
                }
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                Text(value).font(.plex(.footnote)).foregroundStyle(.inkSecondary).lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            if locked {
                Image(systemName: "lock.fill")
                    .font(.glyph(.caption))
                    .foregroundStyle(.inkTertiary)
                    .accessibilityLabel("Set on the server")
            } else {
                Image(systemName: "chevron.down")
                    .font(.glyph(.caption, weight: .semibold))
                    .foregroundStyle(.inkTertiary)
                    .rotationEffect(.degrees(open == part ? 180 : 0))
                    .accessibilityHidden(true)
            }
        }
        .padding(.vertical, Spacing.s)
        .contentShape(Rectangle())
    }

    @ViewBuilder
    private func fields(_ part: ConnectionPart, _ setup: ServerSetup) -> some View {
        switch part {
        case .library:
            field("Folder", \.libraryDir, prompt: "/srv/music", part: part)
        case .navidrome:
            field("Address", \.navidromeUrl, prompt: "http://localhost:4533", part: part, keyboard: .URL)
            field("Admin username", \.navidromeUsername, prompt: "", part: part)
            password(\.navidromePassword, part: part, setup)
        case .soulseek:
            field("Username", \.soulseekUsername, prompt: "", part: part)
            password(\.soulseekPassword, part: part, setup)
            field("Listening port", \.soulseekPort, prompt: "2234", part: part, keyboard: .numberPad)
        }
    }

    private func field(
        _ title: String, _ key: WritableKeyPath<ConnectionDraft, String>, prompt: String, part: ConnectionPart,
        keyboard: UIKeyboardType = .default
    ) -> some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            Text(title).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            TextField(prompt, text: binding(key, part))
                .keyboardType(keyboard)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.done)
                .deluneField(height: 44)
                .disabled(editor.saving != nil || editor.restarting)
        }
        .padding(.vertical, Spacing.xxs)
        .flatListRow()
    }

    /// Typed, sent with Save, then gone. Never filled in: "Saved" says the server has one.
    private func password(_ key: WritableKeyPath<ConnectionDraft, String>, part: ConnectionPart, _ setup: ServerSetup) -> some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            Text("Password").font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            SecureField(editor.draft.hasSavedPassword(part, in: setup) ? "Saved" : "", text: binding(key, part))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.done)
                .onSubmit { if editor.changed(part) { save(part) } }
                .deluneField(height: 44)
                .disabled(editor.saving != nil || editor.restarting)
        }
        .padding(.vertical, Spacing.xxs)
        .flatListRow()
    }

    private func binding(_ key: WritableKeyPath<ConnectionDraft, String>, _ part: ConnectionPart) -> Binding<String> {
        Binding(get: { editor.draft[keyPath: key] }, set: { value in
            editor.draft[keyPath: key] = value
            editor.clearRefusal(part)
        })
    }

    // MARK: Saving

    private func save(_ part: ConnectionPart) {
        Task {
            let check = await editor.save(part) { request in
                try await app.api { try await $0.saveSetup(request) }
            }
            guard let check else {
                if editor.refused[part] != nil { Haptics.error() }
                return
            }
            if check.restarts {
                editor.restarting = true
                let back = await ConnectionsEditor.waitForRestart {
                    (try? await app.api { try await $0.health() }) != nil
                }
                editor.restarting = false
                if !back { editor.refuse(part, "delune didn't come back. Restart it by hand.") }
                app.connection.reconnect()
            }
            await load()
            if editor.refused[part] == nil { open = nil }
        }
    }

    @ViewBuilder
    private func portRows(_ status: SoulseekStatus) -> some View {
        if let port = status.listenPort {
            let word = status.reachable ? "open" : mapping?.state == "mapped" ? "forwarded" : "closed"
            SettingsValue(title: "Port \(port)", value: word, valueColor: status.reachable ? .statusGood : .inkSecondary)
                .flatListRow()
            if mapping?.state == "failed" {
                SettingsValue(title: "Port forwarding", value: mapping?.message ?? "Failed", valueColor: .danger).flatListRow()
            }
        } else {
            SettingsValue(title: "Port", value: "Not listening").flatListRow()
        }
    }
}
