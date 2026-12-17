import AppIntents

/// Siri, Spotlight, the Action button and Shortcuts: "Identify a song with delune".
struct DeluneShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: OpenIdentifyIntent(),
            phrases: [
                "Identify a song with \(.applicationName)",
                "What's playing in \(.applicationName)",
                "\(.applicationName) what's this song",
            ],
            shortTitle: "Identify",
            systemImageName: "waveform"
        )
    }
}
