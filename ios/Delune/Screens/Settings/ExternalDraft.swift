import Foundation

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
