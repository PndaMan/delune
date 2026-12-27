import SwiftUI

/// Settings → Integrations, as on the web (`components/integrations.tsx`): Soulseek first and
/// locked, then each service in the order hunts try them, with its state, Connect (a pasted login
/// with "How to get this", or Sign in with Tidal's link and code), Check, Disconnect, the switch,
/// moving up and down, and the daily limit. The downloader program's arguments stay on the web.
struct IntegrationsSettings: View {
    @Environment(AppModel.self) private var app
    @State private var list: [Integration]?
    @State private var failure: APIError?
    @State private var refusal: String?
    @State private var connecting: String?

    var body: some View {
        SettingsPage("Integrations") {
            SettingsLoad(value: list, error: refusal, failure: failure, retry: { Task { await load() } }) { list in
                HStack(spacing: Spacing.s) {
                    Text("1").font(.plex(.detail)).monospacedDigit().foregroundStyle(.ink).frame(width: 26)
                    Text("Soulseek").font(.plex(.rowTitle)).foregroundStyle(.ink)
                    Spacer()
                    Label("Always first", systemImage: "lock.fill")
                        .font(.plex(.footnote))
                        .foregroundStyle(.statusGood)
                }
                .padding(.vertical, Spacing.s)
                .flatListRow()
                ForEach(list) { integration in
                    IntegrationRow(
                        integration: integration,
                        first: integration.id == list.first?.id,
                        last: integration.id == list.last?.id,
                        connecting: connecting == integration.id,
                        onConnect: { connecting = connecting == integration.id ? nil : integration.id },
                        onChange: keep,
                        onMove: { by in move(integration.provider, by: by, in: list) },
                        onRefusal: { refusal = $0 }
                    )
                }
            }
        }
        .task { await load() }
        .onTopic(["integrations"]) { await load() }
    }

    private func keep(_ next: Integration) {
        refusal = nil
        list = list?.map { $0.id == next.id ? next : $0 }
        if next.credentialSet, next.state == "connected" { connecting = nil }
    }

    private func move(_ provider: String, by: Int, in list: [Integration]) {
        let order = IntegrationText.moved(list.map(\.provider), provider, by: by)
        Task {
            do {
                self.list = try await app.api { try await $0.orderIntegrations(order) }
                Haptics.success()
            } catch {
                refusal = APIError.message(error)
            }
        }
    }

    private func load() async {
        do {
            list = try await app.api { try await $0.integrations() }
            failure = nil
        } catch {
            let failed = APIError.from(error)
            if !failed.isCancelled, list == nil { failure = failed }
        }
    }
}

private struct IntegrationRow: View {
    @Environment(AppModel.self) private var app
    let integration: Integration
    let first: Bool
    let last: Bool
    let connecting: Bool
    let onConnect: () -> Void
    let onChange: (Integration) -> Void
    let onMove: (Int) -> Void
    let onRefusal: (String) -> Void
    @State private var busy = false

    private var tone: Color {
        switch integration.state {
        case "connected": .statusGood
        case "needs-reconnect": .danger
        default: .inkSecondary
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            HStack(spacing: Spacing.s) {
                Text("\(integration.position + 1)")
                    .font(.plex(.detail))
                    .monospacedDigit()
                    .foregroundStyle(integration.inUse ? Color.ink : .inkTertiary)
                    .frame(width: 26)
                VStack(alignment: .leading, spacing: Spacing.xxs) {
                    Text(integration.name).font(.plex(.rowTitle)).foregroundStyle(.ink)
                    Text(IntegrationText.state(integration)).font(.plex(.footnote)).foregroundStyle(tone).lineLimit(2)
                }
                Spacer(minLength: Spacing.s)
                Toggle("Use \(integration.name)", isOn: Binding(
                    get: { integration.enabled },
                    set: { on in save(IntegrationUpdate(enabled: on)) }
                ))
                .labelsHidden()
                .disabled(busy)
            }
            HStack(spacing: Spacing.s) {
                if integration.credentialSet {
                    Button("Check") { let provider = integration.provider; run { try await $0.checkIntegration(provider) } }
                        .rowButton()
                }
                Button(integration.credentialSet ? "Reconnect" : "Connect", action: onConnect).rowButton()
                if integration.credentialSet {
                    Button("Disconnect") { let provider = integration.provider; run { try await $0.disconnectIntegration(provider) } }
                        .rowButton()
                }
                Spacer(minLength: 0)
                Button { onMove(-1) } label: { Image(systemName: "arrow.up") }
                    .accessibilityLabel("Move \(integration.name) up")
                    .rowButton()
                    .disabled(first)
                Button { onMove(1) } label: { Image(systemName: "arrow.down") }
                    .accessibilityLabel("Move \(integration.name) down")
                    .rowButton()
                    .disabled(last)
            }
            .disabled(busy)
            if let line = integration.lastError, integration.state != "connected" {
                Text(line).font(.plex(.footnote)).foregroundStyle(.danger)
            }
            if connecting {
                IntegrationConnect(integration: integration, onChange: onChange, onRefusal: onRefusal)
            }
            Stepper("\(integration.perDay) a day", value: Binding(
                get: { integration.perDay },
                set: { save(IntegrationUpdate(perDay: $0)) }
            ), in: 0...200)
            .font(.plex(.footnote))
            .foregroundStyle(.inkSecondary)
        }
        .padding(.vertical, Spacing.s)
        .flatListRow()
    }

    private func save(_ update: IntegrationUpdate) {
        let provider = integration.provider
        run { try await $0.saveIntegration(provider, update) }
    }

    private func run(_ call: @escaping @Sendable (any DeluneAPI) async throws -> Integration) {
        busy = true
        Task {
            defer { busy = false }
            do {
                onChange(try await app.api(call))
            } catch {
                Haptics.error()
                onRefusal(APIError.message(error))
            }
        }
    }
}

/// The login: pasted (one line, or cookies.txt), or Sign in with Tidal's link and code.
private struct IntegrationConnect: View {
    @Environment(AppModel.self) private var app
    let integration: Integration
    let onChange: (Integration) -> Void
    let onRefusal: (String) -> Void
    @State private var value = ""
    @State private var saving = false
    @State private var login: IntegrationLogin?

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            if integration.credentialKind == "sign-in" {
                Button {
                    startLogin()
                } label: {
                    HStack(spacing: Spacing.xs) {
                        if login?.state == "waiting" { InlineSpinner(.small) }
                        Text("Sign in with \(integration.name)")
                    }
                }
                .rowButton(prominent: true)
                .disabled(login?.state == "waiting")
                if let login, login.state == "waiting", let open = login.open, let url = URL(string: open) {
                    Link("Open \(url.host() ?? open)", destination: url).font(.plex(.body))
                    Text(login.code ?? "")
                        .font(.mono(.detail))
                        .foregroundStyle(.ink)
                        .textSelection(.enabled)
                        .accessibilityLabel("Sign-in code \(login.code ?? "")")
                    Text("Waiting for \(integration.name)…").font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                }
                if let error = login?.error, login?.state == "failed" {
                    Text(error).font(.plex(.footnote)).foregroundStyle(.danger)
                }
            }
            if integration.credentialKind == "lines" {
                TextField("Paste cookies.txt here", text: $value, axis: .vertical)
                    .lineLimit(3...8)
                    .font(.mono(.detail))
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .deluneField(height: 88)
            } else {
                SecureField(integration.provider == "qobuz" ? "id:token" : "Paste the login here", text: $value)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.done)
                    .onSubmit(connect)
                    .deluneField(height: 44)
            }
            Button {
                connect()
            } label: {
                HStack(spacing: Spacing.xs) {
                    if saving { InlineSpinner(.small) }
                    Text("Connect")
                }
            }
            .rowButton(prominent: true)
            .disabled(saving || value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            if let help = IntegrationText.howTo(integration.provider) {
                DisclosureGroup("How to get this") {
                    Text(help).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                }
                .font(.plex(.footnote))
            }
        }
        .padding(.leading, 26 + Spacing.s)
    }

    private func connect() {
        let login = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !login.isEmpty else { return }
        let provider = integration.provider
        saving = true
        Task {
            defer { saving = false }
            do {
                let next = try await app.api { try await $0.saveIntegration(provider, IntegrationUpdate(credential: login)) }
                value = ""
                onChange(next)
            } catch {
                Haptics.error()
                onRefusal(APIError.message(error))
            }
        }
    }

    private func startLogin() {
        let provider = integration.provider
        Task {
            do {
                login = try await app.api { try await $0.startIntegrationLogin(provider) }
                while login?.state == "waiting" {
                    try await Task.sleep(for: .seconds(1.5))
                    login = try await app.api { try await $0.integrationLogin(provider) }
                }
                if login?.state == "done" {
                    Haptics.success()
                    let list = try await app.api { try await $0.integrations() }
                    if let next = list.first(where: { $0.provider == provider }) { onChange(next) }
                }
            } catch {
                guard !APIError.from(error).isCancelled else { return }
                onRefusal(APIError.message(error))
            }
        }
    }
}
