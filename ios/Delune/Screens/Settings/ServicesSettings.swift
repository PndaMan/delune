import SwiftUI

/// Where a service is set up in this app (Apple Settings: the row is the way in). Nil for the
/// ones there's nothing to set (MusicBrainz, Deezer) or that only the server's own setup sets.
extension ServiceStatus {
    var settingsRoute: SettingsRoute? {
        switch id {
        case "navidrome", "soulseek": .connections
        case "lastfm", "listenbrainz": .linkedAccounts
        case "bandcamp": .bandcamp
        case "soundcloud": .follows
        case "ntfy", "discord", "apns": .notifications
        case "ticketmaster": .concerts
        case "external": .sources
        default: nil
        }
    }
}

/// Settings › Server › Services: a flat row per outside service, its state as a glyph, and a
/// Test that checks it now. A reason shows only when something's failing; a test's result
/// takes its place. A row opens where that service is set up.
struct ServicesSettings: View {
    @Environment(AppModel.self) private var app
    @State private var services: [ServiceStatus]?
    @State private var error: APIError?
    @State private var tested: [String: ServiceStatus] = [:]
    @State private var testing: String?

    var body: some View {
        SettingsPage("Services") {
            SettingsLoad(value: services, error: nil, failure: error, retry: { Task { await load() } }) { services in
                ForEach(services) { service in row(service).flatListRow() }
            }
        }
        .refreshable { await load() }
        .task { await load() }
    }

    private func load() async {
        do {
            services = try await app.api { try await $0.services() }
            error = nil
        } catch {
            let failed = APIError.from(error)
            if !failed.isCancelled { self.error = failed }
        }
    }

    /// The page a service's row opens, when this person may open it.
    private func route(_ service: ServiceStatus) -> SettingsRoute? {
        guard let route = service.settingsRoute, route.allowed(for: app.me) else { return nil }
        return route
    }

    private func test(_ service: ServiceStatus) async {
        testing = service.id
        defer { testing = nil }
        do {
            let result = try await app.api { try await $0.testService(service.id) }
            tested[service.id] = result
            if let index = services?.firstIndex(where: { $0.id == result.id }) { services?[index] = result }
            if result.state == .failing { Haptics.error() } else { Haptics.impact() }
        } catch {
            var failed = service
            failed.state = .failing
            failed.reason = APIError.message(error)
            tested[service.id] = failed
            Haptics.error()
        }
    }

    private func row(_ service: ServiceStatus) -> some View {
        let result = tested[service.id]
        let state = result?.state ?? service.state
        let (icon, color, label): (String, Color, String) = switch state {
        case .connected: ("checkmark.circle.fill", .statusGood, "Connected")
        case .failing: ("exclamationmark.circle.fill", .danger, "Not working")
        default: ("circle.dashed", .inkSecondary, "Not set up")
        }
        let line = service.line(tested: result)
        let destination = route(service)
        let summary = HStack(spacing: Spacing.s) {
            Image(systemName: icon)
                .font(.glyph(.headline))
                .foregroundStyle(color)
                .frame(width: 26)
                .accessibilityLabel(label)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(service.name).font(.plex(.rowTitle)).foregroundStyle(.ink)
                if let line {
                    Text(line)
                        .font(.plex(.detail))
                        .foregroundStyle(state == .failing ? Color.danger : Color.inkSecondary)
                        .lineLimit(2)
                }
            }
            Spacer(minLength: Spacing.s)
        }
        .contentShape(Rectangle())
        return HStack(spacing: Spacing.s) {
            if let destination {
                Button { SettingsNavigation.shared.path.append(destination) } label: { summary }
                .buttonStyle(.plain)
                .accessibilityHint(state == .notSetUp ? "Set up" : "Settings")
            } else {
                summary
            }
            if state != .notSetUp {
                Button {
                    Task { await test(service) }
                } label: {
                    if testing == service.id {
                        InlineSpinner(.small)
                    } else {
                        Text("Test").font(.plex(.bodyMedium))
                    }
                }
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(testing == service.id)
            }
        }
        .padding(.vertical, Spacing.s)
    }
}
