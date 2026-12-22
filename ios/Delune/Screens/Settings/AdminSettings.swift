import SwiftUI

// The groups people who manage delune see (spec D §1.5 to §1.14). What this app doesn't edit
// natively (connection passwords, your own downloader) opens on the web.

// MARK: - Health

struct HealthSettings: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var diagnostics: Diagnostics?
    @State private var error: String?
    @State private var checking = false

    private static let areas: [(id: String, title: String)] = [
        ("soulseek", "Soulseek"), ("sharing", "Sharing"), ("library", "Library"), ("downloads", "Downloads"),
        ("services", "Services"),
    ]

    var body: some View {
        SettingsPage("Health") {
            SettingsLoad(value: diagnostics, error: error, retry: { Task { await load() } }) { diagnostics in
                header(diagnostics).titleRow()
                ForEach(Self.areas, id: \.id) { area in
                    let checks = diagnostics.checks.filter { $0.area == area.id }
                    if !checks.isEmpty {
                        Section {
                            ForEach(checks) { check in checkRow(check).flatListRow() }
                        } header: {
                            SettingsHeader(area.title)
                        }
                    }
                }
            }
        }
        .refreshable { await load() }
        .task { await load() }
    }

    private func load() async {
        checking = true
        defer { checking = false }
        do {
            diagnostics = try await app.api { try await $0.diagnostics() }
            error = nil
        } catch {
            self.error = APIError.message(error)
        }
    }

    private func header(_ diagnostics: Diagnostics) -> some View {
        let problems = diagnostics.checks.filter { $0.state == .problem }.count
        let warnings = diagnostics.checks.filter { $0.state == .warning }.count
        let (headline, icon, color): (String, String, Color) =
            problems > 0 ? ("\(Format.plural(problems, "thing")) to fix", "exclamationmark.circle.fill", .danger)
            : warnings > 0 ? ("\(Format.plural(warnings, "thing")) to look at", "exclamationmark.triangle.fill", .qualityHiRes)
            : ("Everything's working", "checkmark.circle.fill", .statusGood)
        return HStack(spacing: Spacing.m) {
            Image(systemName: icon)
                .font(.glyph(.section))
                .foregroundStyle(color)
                .frame(width: 52, height: 52)
                .background(color.opacity(0.15), in: Circle())
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(headline).plexStyle(.headline).foregroundStyle(.ink)
                Text("delune \(diagnostics.version), checked \(When.short(diagnostics.checkedAt))")
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
            }
            Spacer()
            Button { Task { await load() } } label: {
                Image(systemName: "arrow.clockwise")
                    .symbolEffect(.rotate, isActive: checking)
            }
            .buttonStyle(.glass)
            .buttonBorderShape(.circle)
            .controlSize(.large)
            .accessibilityLabel("Check again")
        }
        .padding(.vertical, Spacing.s)
    }

    private func checkRow(_ check: DiagnosticCheck) -> some View {
        let (icon, color): (String, Color) = switch check.state {
        case .problem: ("exclamationmark.circle.fill", .danger)
        case .warning: ("exclamationmark.triangle.fill", .qualityHiRes)
        case .ok: ("checkmark.circle.fill", .statusGood)
        default: ("info.circle", .inkSecondary)
        }
        let needsYou = check.state == .problem || check.state == .warning
        return HStack(alignment: .top, spacing: Spacing.s) {
            Image(systemName: icon).font(.glyph(.headline)).foregroundStyle(color).frame(width: 26).padding(.top, Spacing.hair)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(check.title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                Text(check.summary).font(.plex(.detail)).foregroundStyle(.inkSecondary)
                if needsYou, let fix = check.fix {
                    Text(fix).font(.plex(.detail)).foregroundStyle(.ink).padding(.top, Spacing.hair)
                }
                if needsYou, let link = check.link {
                    Button("Fix") { router.open(link: link) }
                        .rowButton()
                        .padding(.top, Spacing.xxs)
                }
            }
        }
        .padding(.vertical, Spacing.s)
    }
}

// MARK: - Downloads (transfer limits) and Sharing

/// Loads `GET /sharing` and saves each change as it's made: the server applies it straight away,
/// so there's no save button and no restart. A refused change rolls back with the server's reason.
@MainActor
@Observable
final class SharingDraft {
    var document: SharingDocument?
    /// What the screen shows: the saved settings with any change not yet saved.
    var draft: [String: JSONValue] = [:] {
        didSet { if draft != oldValue { scheduleSave() } }
    }
    var error: String?
    var saving = false
    /// The settings that didn't save, for Try again.
    var failed: [String: JSONValue]?
    /// The port being typed, saved after a pause.
    var port: Int? {
        didSet { if port != oldValue { schedulePort() } }
    }

    @ObservationIgnored private weak var app: AppModel?
    @ObservationIgnored private var pending: Task<Void, Never>?
    @ObservationIgnored private var pendingPort: Task<Void, Never>?

    /// Typing pauses this long before a change is sent; switches feel instant at this length too.
    private static let settle: Duration = .milliseconds(450)

    func load(_ app: AppModel) async {
        self.app = app
        do {
            let loaded = try await app.api { try await $0.sharing() }
            adopt(loaded)
            error = nil
        } catch {
            self.error = APIError.message(error)
        }
    }

    /// Show what the server has, without sending it back.
    private func adopt(_ loaded: SharingDocument) {
        document = loaded
        pending?.cancel()
        pendingPort?.cancel()
        withoutSaving { draft = loaded.settings; port = loaded.listenPort }
    }

    @ObservationIgnored private var quiet = false
    private func withoutSaving(_ change: () -> Void) {
        quiet = true
        change()
        quiet = false
    }

    private func scheduleSave() {
        guard !quiet, document != nil else { return }
        pending?.cancel()
        pending = Task { [weak self] in
            try? await Task.sleep(for: Self.settle)
            guard !Task.isCancelled else { return }
            await self?.save()
        }
    }

    private func save() async {
        guard let app, let document, draft != document.settings else { return }
        saving = true
        defer { saving = false }
        let settings = draft
        do {
            let saved = try await app.api { try await $0.saveSharing(settings) }
            self.document = saved
            // Keep anything changed while this was on its way; it's saved next.
            if draft == settings { withoutSaving { draft = saved.settings } }
            error = nil
            failed = nil
        } catch {
            Haptics.error()
            self.error = APIError.message(error)
            failed = settings
            withoutSaving { draft = document.settings }
        }
    }

    /// Sends the change that failed again.
    func retry() {
        guard let failed else { return }
        error = nil
        draft = failed
    }

    private func schedulePort() {
        guard !quiet, let port, port != document?.listenPort else { return }
        pendingPort?.cancel()
        pendingPort = Task { [weak self] in
            try? await Task.sleep(for: .seconds(1))
            guard !Task.isCancelled else { return }
            await self?.savePort(port)
        }
    }

    private func savePort(_ port: Int) async {
        guard let app else { return }
        do {
            let saved = try await app.api { try await $0.setSharingPort(port) }
            document = saved
            error = nil
        } catch {
            Haptics.error()
            self.error = APIError.message(error)
            withoutSaving { self.port = document?.listenPort }
        }
    }

    func number(_ key: String) -> Binding<Int?> {
        Binding(get: { self.draft[key]?.int }, set: { self.draft[key] = $0.map { .int(Int64($0)) } ?? .null })
    }

    func flag(_ key: String) -> Binding<Bool> {
        Binding(get: { self.draft[key]?.bool ?? false }, set: { self.draft[key] = .bool($0) })
    }

    /// A switch that's on unless turned off (auto-reconnect).
    func flag(_ key: String, default value: Bool) -> Binding<Bool> {
        Binding(get: { self.draft[key]?.bool ?? value }, set: { self.draft[key] = .bool($0) })
    }
}

struct TransferSettings: View {
    @Environment(AppModel.self) private var app
    @State private var model = SharingDraft()

    var body: some View {
        SettingsPage("Downloads") {
            SettingsLoad(value: model.document, error: model.error, retry: { Task { await model.load(app) } }) { _ in
                SettingsNumberField(title: "Albums at once", value: model.number("downloads_at_once")).flatListRow()
                SettingsNumberField(title: "Download limit, KiB/s", value: model.number("download_limit_kib")).flatListRow()
                SettingsNumberField(title: "Upload limit, KiB/s", value: model.number("speed_limit_kib")).flatListRow()
                ScheduleSection(model: model)
                if let error = model.error {
                    SaveErrorRow(message: error, retry: model.failed == nil ? nil : { model.retry() }).titleRow()
                }
            }
        }
        .task { await model.load(app) }
    }
}

struct SharingSettings: View {
    @Environment(AppModel.self) private var app
    @State private var model = SharingDraft()
    @State private var rescanning = false

    var body: some View {
        SettingsPage("Sharing") {
            SettingsLoad(value: model.document, error: model.error, retry: { Task { await model.load(app) } }) { document in
                SettingsToggle(
                    title: "Share my library on Soulseek", isOn: model.flag("enabled"),
                    disabled: document.libraryDir == nil
                )
                .flatListRow()
                if document.settings["enabled"]?.bool == true {
                    HStack {
                        if document.scanning {
                            StatusLine(text: "Indexing your library", color: .inkSecondary, spinning: true)
                        } else if let error = document.error {
                            Text(error).font(.plex(.detail)).foregroundStyle(.danger)
                        } else {
                            Text("\(document.files.formatted()) files in \(document.folders.formatted()) folders")
                                .font(.plex(.detail))
                                .foregroundStyle(.inkSecondary)
                        }
                        Spacer()
                        Button("Rescan") {
                            rescanning = true
                            Task {
                                try? await app.api { try await $0.rescanShares() }
                                await model.load(app)
                                rescanning = false
                            }
                        }
                        .font(.plex(.bodyMedium))
                        .buttonStyle(.glass)
                        .controlSize(.small)
                        .disabled(document.scanning || rescanning)
                    }
                    .padding(.vertical, Spacing.xs)
                    .flatListRow()
                }
                Section {
                    SettingsNumberField(title: "Upload slots", value: model.number("slots"), placeholder: "4").flatListRow()
                    SettingsNumberField(title: "Files per person", value: model.number("queue_per_user"), placeholder: "200")
                        .flatListRow()
                    SettingsToggle(title: "Only share with people who share", isOn: model.flag("refuse_leechers")).flatListRow()
                } header: {
                    SettingsHeader("Uploads")
                }
                Section {
                    SettingsToggle(title: "Away", isOn: model.flag("away")).flatListRow()
                    SettingsToggle(title: "Reconnect automatically", isOn: model.flag("auto_reconnect", default: true))
                        .flatListRow()
                    if document.portLocked {
                        SettingsValue(title: "Port", value: document.listenPort.map(String.init) ?? "Not listening")
                            .flatListRow()
                    } else {
                        SettingsNumberField(
                            title: "Port", value: Binding(get: { model.port }, set: { model.port = $0 }),
                            placeholder: "2234", grouping: false
                        )
                        .flatListRow()
                    }
                    SettingsToggle(title: "Forward the port automatically", isOn: model.flag("upnp")).flatListRow()
                } header: {
                    SettingsHeader("Connection")
                }
                SharingProfileSection(model: model)
                if let error = model.error {
                    SaveErrorRow(message: error, retry: model.failed == nil ? nil : { model.retry() }).titleRow()
                }
            }
        }
        .task { await model.load(app) }
    }
}

// MARK: - Automation

struct AutomationSettingsView: View {
    @Environment(AppModel.self) private var app
    @State private var settings: AutomationSettings?
    @State private var error: String?
    @State private var saveError: String?
    @State private var failed: AutomationSettings?

    var body: some View {
        SettingsPage("Automation") {
            SettingsLoad(value: settings, error: error, retry: { Task { await load() } }) { settings in
                Picker(selection: binding(\.preferredQuality, settings)) {
                    ForEach(PreferredQuality.allCases) { Text($0.label).tag($0) }
                } label: {
                    Text("Best copy").font(.plex(.rowTitle)).foregroundStyle(.ink)
                }
                .pickerStyle(.menu)
                .tint(.inkSecondary)
                .padding(.vertical, Spacing.xs)
                .flatListRow()
                SettingsToggle(title: "Quality upgrades", isOn: binding(\.qualityUpgrades, settings)).flatListRow()
                if settings.qualityUpgrades {
                    Picker(selection: binding(\.upgradeTo, settings)) {
                        Text("Lossless").tag(MinQuality.lossless)
                        Text("Hi-res").tag(MinQuality.hiRes)
                    } label: {
                        Text("Upgrade to").font(.plex(.rowTitle)).foregroundStyle(.ink)
                    }
                    .pickerStyle(.menu)
                    .tint(.inkSecondary)
                    .padding(.vertical, Spacing.xs)
                    .flatListRow()
                }
                SettingsToggle(title: "Download what it finds", isOn: binding(\.autoDownload, settings)).flatListRow()
                if let saveError {
                    SaveErrorRow(message: saveError, retry: failed.map { next -> () -> Void in { save(next) } }).titleRow()
                }
            }
        }
        .animation(.smooth, value: settings?.qualityUpgrades)
        .task { await load() }
    }

    private func load() async {
        do {
            settings = try await app.api { try await $0.automation() }
        } catch {
            self.error = APIError.message(error)
        }
    }

    private func binding<T>(_ key: WritableKeyPath<AutomationSettings, T>, _ current: AutomationSettings) -> Binding<T> {
        Binding(get: { (settings ?? current)[keyPath: key] }, set: { value in
            var next = settings ?? current
            next[keyPath: key] = value
            save(next)
        })
    }

    /// Shown at once and sent now; a refusal puts the saved settings back with the reason.
    private func save(_ next: AutomationSettings) {
        let before = settings
        settings = next
        saveError = nil
        Task {
            do {
                settings = try await app.api { try await $0.setAutomation(next) }
                failed = nil
            } catch {
                Haptics.error()
                settings = before
                saveError = APIError.message(error)
                failed = next
            }
        }
    }
}

// MARK: - Library and imports

struct LibrarySettings: View {
    @Environment(AppModel.self) private var app
    @State private var options: ImportOptions?
    @State private var error: String?
    @State private var saveError: String?
    @State private var failed: ImportOptions?

    var body: some View {
        SettingsPage("Imports") {
            SettingsLoad(value: options, error: error, retry: { Task { await load() } }) { options in
                Picker(selection: Binding(get: { self.options?.lyrics ?? options.lyrics }, set: { lyrics in
                    var next = self.options ?? options
                    next.lyrics = lyrics
                    save(next)
                })) {
                    ForEach(LyricsMode.allCases) { Text($0.label).tag($0) }
                } label: {
                    Text("Lyrics").font(.plex(.rowTitle)).foregroundStyle(.ink)
                }
                .pickerStyle(.menu)
                .tint(.inkSecondary)
                .padding(.vertical, Spacing.xs)
                .flatListRow()
                SettingsToggle(
                    title: "Cover art inside each track",
                    isOn: Binding(get: { self.options?.embedCover ?? options.embedCover }, set: { on in
                        var next = self.options ?? options
                        next.embedCover = on
                        save(next)
                    })
                )
                .flatListRow()
                if let saveError {
                    SaveErrorRow(message: saveError, retry: failed.map { next -> () -> Void in { save(next) } }).titleRow()
                }
                NavigationLink(value: SettingsRoute.naming) {
                    SettingsLabel(title: "File naming", systemImage: "folder")
                }
                .flatListRow()
            }
        }
        .task { await load() }
    }

    private func load() async {
        do {
            options = try await app.api { try await $0.importOptions() }
        } catch {
            self.error = APIError.message(error)
        }
    }

    private func save(_ next: ImportOptions) {
        let before = options
        options = next
        saveError = nil
        Task {
            do {
                options = try await app.api { try await $0.setImportOptions(next) }
                failed = nil
            } catch {
                Haptics.error()
                options = before
                saveError = APIError.message(error)
                failed = next
            }
        }
    }
}

// MARK: - Connections

struct ConnectionSettings: View {
    @Environment(AppModel.self) private var app
    @State private var setup: ServerSetup?
    @State private var mapping: PortMappingInfo?
    @State private var error: String?

    var body: some View {
        SettingsPage("Connections") {
            SettingsLoad(value: setup, error: error, retry: { Task { await load() } }) { setup in
                connection("Music folder", "folder", setup.libraryDir ?? "Not set", ok: setup.libraryDir != nil)
                connection(
                    "Navidrome", "server.rack",
                    setup.navidromeUrl.map { url in
                        [URL(string: url)?.host() ?? url, setup.navidromeUsername].compactMap { $0 }.joined(separator: ", ")
                    } ?? "Not connected",
                    ok: setup.navidromeUrl != nil)
                connection(
                    "Soulseek", "water.waves",
                    setup.soulseekUsername.map { name in
                        setup.soulseekPort.map { "\(name), port \($0)" } ?? name
                    } ?? "Not signed in",
                    ok: app.soulseek?.state == .online)
                WebSettingsLink(title: "Change connections", section: "connections")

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
            setup = try await app.api { try await $0.serverSetup() }
            mapping = try? await app.api { try await $0.portMapping() }
            await app.refreshSoulseek()
        } catch {
            self.error = APIError.message(error)
        }
    }

    private func connection(_ title: String, _ icon: String, _ value: String, ok: Bool) -> some View {
        HStack(spacing: Spacing.s) {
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
        }
        .padding(.vertical, Spacing.s)
        .flatListRow()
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

// MARK: - Other sources

struct SourcesSettings: View {
    @Environment(AppModel.self) private var app
    @State private var sources: [SourceInfo]?
    @State private var error: String?

    var body: some View {
        SettingsPage("Other sources") {
            SettingsLoad(value: sources, error: error, retry: { Task { await load() } }) { sources in
                let ordered = sources.sorted { ($0.order ?? .max) < ($1.order ?? .max) }
                ForEach(Array(ordered.enumerated()), id: \.element.id) { index, source in
                    HStack(spacing: Spacing.s) {
                        Text("\(index + 1)")
                            .font(.plex(.detail))
                            .monospacedDigit()
                            .foregroundStyle(source.enabled ? Color.ink : .inkTertiary)
                            .frame(width: 26)
                        Text(source.name)
                            .font(.plex(.rowTitle))
                            .foregroundStyle(source.enabled ? Color.ink : .inkSecondary)
                        Spacer()
                        if source.role == "peer-to-peer" {
                            Label("Always first", systemImage: "lock.fill")
                                .font(.plex(.footnote))
                                .foregroundStyle(.statusGood)
                        } else if !source.enabled {
                            Text("Not available yet").font(.plex(.footnote)).foregroundStyle(.inkTertiary)
                        }
                    }
                    .padding(.vertical, Spacing.s)
                    .flatListRow()
                }
            }
            ExternalSourceRows()
        }
        .task { await load() }
    }

    private func load() async {
        do {
            sources = try await app.api { try await $0.sources() }
        } catch {
            self.error = APIError.message(error)
        }
    }
}

/// The outside downloader: a command the server runs, or a webhook it POSTs to.
struct ExternalSourceRows: View {
    @Environment(AppModel.self) private var app
    @State private var saved: ExternalSource?
    @State private var enabled = false
    @State private var mode = "command"
    @State private var program = ""
    @State private var arguments = ""
    @State private var check = ""
    @State private var webhook = ""
    @State private var secret = ""
    @State private var name = ""
    @State private var fallback = false
    @State private var perDay = 5
    @State private var working = false
    @State private var result: ExternalTest?
    @State private var problem: String?

    private var dirty: Bool {
        guard let saved else { return false }
        return enabled != saved.enabled
            || mode != (saved.mode ?? "command")
            || program != saved.program
            || arguments != saved.arguments.joined(separator: "\n")
            || check != (saved.checkArguments ?? []).joined(separator: " ")
            || webhook != (saved.webhookUrl ?? "")
            || !secret.isEmpty
            || name != (saved.customName ?? "")
            || fallback != (saved.fallback ?? false)
            || perDay != (saved.fallbackPerDay ?? 5)
    }

    var body: some View {
        Group {
            if saved != nil {
                SettingsHeader("Your own downloader")
                SettingsToggle(title: "Use my own downloader", isOn: $enabled).flatListRow()
                if enabled {
                    field("Name", text: $name, placeholder: saved?.displayName ?? "yt-dlp")
                    Picker("Mode", selection: $mode) {
                        Text("Command").tag("command")
                        Text("Webhook").tag("webhook")
                    }
                    .pickerStyle(.segmented)
                    .padding(.vertical, Spacing.s)
                    .flatListRow()
                    if mode == "webhook" {
                        field("Address", text: $webhook, placeholder: "https://downloader.example.com/hook", url: true)
                        VStack(alignment: .leading, spacing: Spacing.xxs) {
                            Text("Secret").font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                            SecureField(saved?.secretSet == true ? "Saved" : "None", text: $secret)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .deluneField(height: 44)
                        }
                        .padding(.vertical, Spacing.xxs)
                        .flatListRow()
                    } else {
                        field("Program", text: $program, placeholder: "yt-dlp")
                        VStack(alignment: .leading, spacing: Spacing.xxs) {
                            Text("Arguments").font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                            TextField("{url}", text: $arguments, axis: .vertical)
                                .lineLimit(3...8)
                                .font(.mono(.detail))
                                .foregroundStyle(.ink)
                                .tint(.brand)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .padding(.horizontal, Spacing.m)
                                .padding(.vertical, Spacing.s)
                                .background(Color.surface.opacity(0.7), in: RoundedRectangle(cornerRadius: Radius.xl, style: .continuous))
                                .overlay(
                                    RoundedRectangle(cornerRadius: Radius.xl, style: .continuous)
                                        .strokeBorder(Color.fieldBorder, lineWidth: 1)
                                )
                        }
                        .padding(.vertical, Spacing.xxs)
                        .flatListRow()
                        field("Check with", text: $check, placeholder: "--version")
                    }
                    SettingsToggle(title: "Use as fallback", isOn: $fallback).flatListRow()
                    if fallback {
                        Stepper("\(perDay) a day", value: $perDay, in: 0...50)
                            .font(.plex(.body))
                            .foregroundStyle(.ink)
                            .padding(.vertical, Spacing.xs)
                            .flatListRow()
                    }
                }
                actions
            }
        }
        .task { await load() }
    }

    @ViewBuilder private var actions: some View {
        HStack(spacing: Spacing.s) {
            if dirty {
                Button(action: save) {
                    HStack(spacing: Spacing.xs) {
                        if working { InlineSpinner(.small) }
                        Text("Save")
                    }
                }
                .buttonStyle(.glassProminent)
                .disabled(working)
            } else if saved?.enabled == true {
                Button(action: test) {
                    HStack(spacing: Spacing.xs) {
                        if working { InlineSpinner(.small) }
                        Text("Test")
                    }
                }
                .buttonStyle(.glass)
                .disabled(working)
            }
            if let result, !dirty {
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
        if let problem {
            Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
        }
    }

    private func field(_ title: String, text: Binding<String>, placeholder: String, url: Bool = false) -> some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            Text(title).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            TextField(placeholder, text: text)
                .keyboardType(url ? .URL : .default)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .deluneField(height: 44)
        }
        .padding(.vertical, Spacing.xxs)
        .flatListRow()
    }

    private func show(_ source: ExternalSource) {
        saved = source
        enabled = source.enabled
        mode = source.mode ?? "command"
        program = source.program
        arguments = source.arguments.joined(separator: "\n")
        check = (source.checkArguments ?? []).joined(separator: " ")
        webhook = source.webhookUrl ?? ""
        secret = ""
        name = source.customName ?? ""
        fallback = source.fallback ?? false
        perDay = source.fallbackPerDay ?? 5
    }

    private func load() async {
        if let source = try? await app.api({ try await $0.externalSource() }) {
            show(source)
        }
    }

    private func save() {
        let words = { (text: String, separator: Character) in
            text.split(separator: separator).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        }
        let update = ExternalSourceUpdate(
            enabled: enabled, mode: mode, program: program.trimmingCharacters(in: .whitespaces),
            arguments: words(arguments, "\n"), checkArguments: words(check, " "),
            webhookUrl: webhook.trimmingCharacters(in: .whitespaces), secret: secret.isEmpty ? nil : secret,
            name: name.trimmingCharacters(in: .whitespaces), fallback: fallback, fallbackPerDay: perDay
        )
        working = true
        problem = nil
        result = nil
        Task {
            defer { working = false }
            do {
                let next = try await app.api { try await $0.saveExternalSource(update) }
                show(next)
                Haptics.success()
            } catch {
                problem = APIError.message(error)
                Haptics.error()
            }
        }
    }

    private func test() {
        working = true
        problem = nil
        Task {
            defer { working = false }
            do {
                result = try await app.api { try await $0.testExternalSource() }
            } catch {
                problem = APIError.message(error)
            }
        }
    }
}
