import SwiftUI

/// What "Your own downloader" shows, kept apart from what's saved so a change the server would
/// refuse waits here instead of being sent. Mirrors the server's checks (external.rs `update`):
/// a command needs a program and arguments with `{url}` and `{output}`, a webhook its address.
/// There's no secret in here: it saves only on its own submit and never comes back.
struct ExternalDraft: Equatable, Sendable {
    var enabled = false
    var mode = "command"
    var program = ""
    /// One argument a line.
    var arguments = ""
    /// Words split on spaces.
    var check = ""
    var webhook = ""
    var name = ""
    var fallback = false
    var perDay = 5

    init() {}

    init(_ source: ExternalSource) {
        enabled = source.enabled
        mode = source.mode ?? "command"
        program = source.program
        arguments = source.arguments.joined(separator: "\n")
        check = (source.checkArguments ?? []).joined(separator: " ")
        webhook = source.webhookUrl ?? ""
        name = source.customName ?? ""
        fallback = source.fallback ?? false
        perDay = source.fallbackPerDay ?? 5
    }

    var isWebhook: Bool { mode == "webhook" }

    var argumentList: [String] { Self.words(arguments, "\n") }

    static func words(_ text: String, _ separator: Character) -> [String] {
        text.split(separator: separator).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    /// Why the server would refuse this as it is (its own words), or nil when it can be saved.
    /// Off can always be saved.
    var problem: String? {
        guard enabled else { return nil }
        if isWebhook {
            return webhook.trimmingCharacters(in: .whitespaces).isEmpty ? "Give the webhook's address." : nil
        }
        if program.trimmingCharacters(in: .whitespaces).isEmpty { return "Name the program delune should run." }
        let arguments = argumentList
        if !arguments.contains(where: { $0.contains("{url}") }) { return "One argument has to contain {url}." }
        if !arguments.contains(where: { $0.contains("{output}") }) {
            return "One argument has to contain {output}, the folder to write to."
        }
        return nil
    }

    var saveable: Bool { problem == nil }

    /// The settings as the server takes them, keeping the saved secret.
    var update: ExternalSourceUpdate { update(secret: nil) }

    /// The same with a new secret: only from the secret's own submit.
    func update(secret: String?) -> ExternalSourceUpdate {
        ExternalSourceUpdate(
            enabled: enabled, mode: mode, program: program.trimmingCharacters(in: .whitespaces),
            arguments: argumentList, checkArguments: Self.words(check, " "),
            webhookUrl: webhook.trimmingCharacters(in: .whitespaces), secret: secret,
            name: name.trimmingCharacters(in: .whitespaces), fallback: fallback, fallbackPerDay: perDay
        )
    }
}

/// The outside downloader: a command the server runs, or a webhook it POSTs to. Every change
/// saves as it's made, like every other setting: switches and the mode at once, fields when
/// they're left or Return is pressed, and only once the program and its arguments make sense
/// together. A refusal snaps back with the server's reason under the rows. The webhook secret
/// is the exception: it's sent only when submitted, and never shown again.
struct ExternalSourceRows: View {
    @Environment(AppModel.self) private var app
    @State private var saved: ExternalSource?
    @State private var draft = ExternalDraft()
    @State private var loadError: APIError?
    @State private var secret = ""
    @State private var saving = false
    /// The newest save; an older one answering late doesn't overwrite what's showing.
    @State private var generation = 0
    @State private var testing = false
    @State private var result: ExternalTest?
    @State private var refusal: String?
    @State private var savedSecretAt: Date?

    private var savedDraft: ExternalDraft? { saved.map { ExternalDraft($0) } }

    var body: some View {
        // The header always shows: a list never runs `.task` for a group with no rows.
        Group {
            SettingsHeader("Your own downloader")
            if saved != nil {
                rows
            } else if let loadError {
                ReasonLine(error: loadError) { Task { await load() } }
                    .padding(.vertical, Spacing.s)
                    .titleRow()
            }
        }
        .task { await load() }
        // Another screen's change, unless something here is still waiting to go.
        .onTopic(["external"]) {
            if !saving, savedDraft == draft { await load() }
        }
    }

    @ViewBuilder private var rows: some View {
        SettingsToggle(title: "Use my own downloader", isOn: edit(\.enabled)).flatListRow()
        if draft.enabled {
            field("Name", \.name, placeholder: saved?.displayName ?? "yt-dlp")
            Picker("Mode", selection: edit(\.mode)) {
                Text("Command").tag("command")
                Text("Webhook").tag("webhook")
            }
            .pickerStyle(.segmented)
            .padding(.vertical, Spacing.s)
            .flatListRow()
            if draft.isWebhook {
                field("Address", \.webhook, placeholder: "https://downloader.example.com/hook", url: true)
                secretRow
            } else {
                field("Program", \.program, placeholder: "yt-dlp")
                field("Arguments", \.arguments, placeholder: "{url}", lines: true)
                field("Check with", \.check, placeholder: "--version")
            }
            SettingsToggle(title: "Use as fallback", isOn: edit(\.fallback)).flatListRow()
            if draft.fallback {
                Stepper("\(draft.perDay) a day", value: edit(\.perDay), in: 0...50)
                    .font(.plex(.body))
                    .foregroundStyle(.ink)
                    .padding(.vertical, Spacing.xs)
                    .flatListRow()
            }
        }
        if let line = refusal ?? draft.problem {
            SaveErrorRow(message: line).titleRow()
        }
        if saved?.enabled == true, draft == savedDraft {
            HStack(spacing: Spacing.s) {
                Button(action: test) {
                    HStack(spacing: Spacing.xs) {
                        if testing { InlineSpinner(.small) }
                        Text("Test")
                    }
                }
                .buttonStyle(.glass)
                .disabled(testing)
                if let result {
                    Text(result.line)
                        .font(.plex(.footnote))
                        .foregroundStyle(result.ok ? Color.statusGood : .danger)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .font(.plex(.bodyMedium))
            .padding(.vertical, Spacing.s)
            .titleRow()
        }
    }

    /// Typed, then sent with Set (or Return). The field empties once it's saved; only "Saved"
    /// says one is there.
    private var secretRow: some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            Text("Secret").font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            HStack(spacing: Spacing.s) {
                SecureField(saved?.secretSet == true ? "Saved" : "None", text: $secret)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.done)
                    .onSubmit(saveSecret)
                    .deluneField(height: 44)
                if secret.isEmpty {
                    SavedTick(at: savedSecretAt)
                } else {
                    Button("Set", action: saveSecret)
                        .rowButton(prominent: true)
                        .disabled(saving)
                }
            }
        }
        .padding(.vertical, Spacing.xxs)
        .flatListRow()
    }

    private func field(
        _ title: String, _ key: WritableKeyPath<ExternalDraft, String>, placeholder: String, url: Bool = false,
        lines: Bool = false
    ) -> some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            Text(title).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            let input = CommitTextField(placeholder, value: draft[keyPath: key], axis: lines ? .vertical : .horizontal) { text in
                var next = draft
                next[keyPath: key] = text
                commit(next)
            }
            .keyboardType(url ? .URL : .default)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            if lines {
                input
                    .lineLimit(3...8)
                    .font(.mono(.detail))
                    .foregroundStyle(.ink)
                    .tint(.brand)
                    .padding(.horizontal, Spacing.m)
                    .padding(.vertical, Spacing.s)
                    .background(Color.surface.opacity(0.7), in: RoundedRectangle(cornerRadius: Radius.xl, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: Radius.xl, style: .continuous)
                            .strokeBorder(Color.fieldBorder, lineWidth: 1)
                    )
            } else {
                input.deluneField(height: 44)
            }
        }
        .padding(.vertical, Spacing.xxs)
        .flatListRow()
    }

    private func edit<T>(_ key: WritableKeyPath<ExternalDraft, T>) -> Binding<T> {
        Binding(get: { draft[keyPath: key] }, set: { value in
            var next = draft
            next[keyPath: key] = value
            commit(next)
        })
    }

    /// Shows `next` and saves it when the server would take it; until then it waits here with
    /// the reason it can't go yet.
    private func commit(_ next: ExternalDraft) {
        refusal = nil
        result = nil
        withAnimation(.smooth) { draft = next }
        guard next.saveable, let saved, next != ExternalDraft(saved) else { return }
        send(next.update, showing: next)
    }

    /// `showing`: the draft that was sent, which becomes the saved one's tidy form once it's in.
    private func send(_ update: ExternalSourceUpdate, showing sent: ExternalDraft? = nil, secret: Bool = false) {
        generation += 1
        let this = generation
        saving = true
        Task {
            do {
                let next = try await app.api { try await $0.saveExternalSource(update) }
                guard this == generation else { return }
                saved = next
                if let sent, draft == sent { draft = ExternalDraft(next) }
                // What's typed since stays; what was sent is now what's saved.
                if secret {
                    self.secret = ""
                    savedSecretAt = Date()
                    Haptics.success()
                }
            } catch {
                guard !APIError.from(error).isCancelled, this == generation else { return }
                Haptics.error()
                withAnimation(.smooth) {
                    if let saved { draft = ExternalDraft(saved) }
                    refusal = APIError.message(error)
                }
            }
            if this == generation { saving = false }
        }
    }

    /// The secret goes with the saved settings, never with an edit that isn't saved yet.
    private func saveSecret() {
        let value = secret.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.isEmpty, let saved else { return }
        refusal = nil
        send(ExternalDraft(saved).update(secret: value), secret: true)
    }

    private func load() async {
        do {
            let source = try await app.api { try await $0.externalSource() }
            saved = source
            draft = ExternalDraft(source)
            loadError = nil
        } catch {
            let failed = APIError.from(error)
            if !failed.isCancelled, saved == nil { loadError = failed }
        }
    }

    private func test() {
        testing = true
        refusal = nil
        Task {
            defer { testing = false }
            do {
                result = try await app.api { try await $0.testExternalSource() }
            } catch {
                refusal = APIError.message(error)
            }
        }
    }
}
