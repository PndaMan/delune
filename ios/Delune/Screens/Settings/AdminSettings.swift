import SwiftUI

// The groups people who manage delune see (spec D §1.5 to §1.14). What this app doesn't edit
// natively (file naming, the library check, connection passwords, your own downloader) opens on
// the web.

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
            self.error = APIError.from(error).localizedDescription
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
                .font(.system(size: 24))
                .foregroundStyle(color)
                .frame(width: 52, height: 52)
                .background(color.opacity(0.15), in: Circle())
            VStack(alignment: .leading, spacing: 3) {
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
            Image(systemName: icon).font(.system(size: 17)).foregroundStyle(color).frame(width: 26).padding(.top, 2)
            VStack(alignment: .leading, spacing: 3) {
                Text(check.title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                Text(check.summary).font(.plex(.detail)).foregroundStyle(.inkSecondary)
                if needsYou, let fix = check.fix {
                    Text(fix).font(.plex(.detail)).foregroundStyle(.ink).padding(.top, 2)
                }
                if needsYou, let link = check.link {
                    Button("Fix") { router.open(link: link) }
                        .font(.plex(.bodyMedium))
                        .buttonStyle(.glass)
                        .controlSize(.small)
                        .padding(.top, 4)
                }
            }
        }
        .padding(.vertical, 10)
    }
}

// MARK: - People

struct PeopleSettings: View {
    @Environment(AppModel.self) private var app
    @State private var people: People?
    @State private var error: String?

    var body: some View {
        SettingsPage("People") {
            if app.me?.mode == .open {
                Text("Connect delune to Navidrome to let other people sign in.")
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .titleRow()
            } else {
                SettingsLoad(value: people, error: error, retry: { Task { await load() } }) { people in
                    SettingsToggle(
                        title: "Imports need an admin's approval",
                        isOn: Binding(get: { people.requireApproval }, set: { on in setApproval(on) })
                    )
                    .flatListRow()
                    Section {
                        ForEach(people.people) { person in
                            NavigationLink(value: SettingsRoute.person(person.username)) {
                                HStack(spacing: Spacing.s) {
                                    AvatarView(username: person.username, version: person.avatar, size: 40)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(person.username.firstName).font(.plex(.rowTitle)).foregroundStyle(.ink)
                                        Text("\(person.admin ? "Admin" : "Member"), signed in \(When.short(person.lastLogin))")
                                            .font(.plex(.footnote))
                                            .foregroundStyle(.inkSecondary)
                                    }
                                }
                                .padding(.vertical, 8)
                            }
                            .flatListRow()
                        }
                    } header: {
                        SettingsHeader(Format.plural(people.people.count, "person", "people"))
                    }
                }
            }
        }
        .task { await load() }
    }

    private func load() async {
        do {
            people = try await app.api { try await $0.people() }
            PeopleCache.shared.people = people
        } catch {
            self.error = APIError.from(error).localizedDescription
        }
    }

    private func setApproval(_ on: Bool) {
        people?.requireApproval = on
        Task {
            do {
                people = try await app.api { try await $0.setRequireApproval(on) }
                PeopleCache.shared.people = people
            } catch {
                self.error = APIError.from(error).localizedDescription
                await load()
            }
        }
    }
}

/// The people list, shared with each person's screen so a change shows on both.
@MainActor
@Observable
final class PeopleCache {
    static let shared = PeopleCache()
    var people: People?
}

/// One person: what they may do, as switches.
struct PersonSettings: View {
    let username: String
    @Environment(AppModel.self) private var app
    @State private var cache = PeopleCache.shared
    @State private var problem: String?
    @State private var confirmingSignOut = false

    private var person: Person? { cache.people?.people.first { $0.username == username } }

    var body: some View {
        SettingsPage(username.firstName) {
            if let person {
                HStack(spacing: Spacing.m) {
                    AvatarView(username: person.username, version: person.avatar, size: 64)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(person.admin ? "Admin" : "Member").font(.plex(.rowTitle)).foregroundStyle(.ink)
                        Text("Signed in \(When.short(person.lastLogin)), \(Format.plural(person.sessions, "device"))")
                            .font(.plex(.footnote))
                            .foregroundStyle(.inkSecondary)
                    }
                }
                .padding(.vertical, Spacing.xs)
                .titleRow()

                if person.admin {
                    Text("Admins can do everything. Roles come from Navidrome.")
                        .font(.plex(.detail))
                        .foregroundStyle(.inkSecondary)
                        .titleRow()
                } else {
                    Section {
                        toggle("Search", \.search, person)
                        toggle("Download", \.download, person)
                        toggle("Ask for albums", \.request, person)
                        toggle(
                            "Skip approval", \.skipApproval, person,
                            disabled: cache.people?.requireApproval == false)
                        toggle("Manage", \.manage, person)
                    } header: {
                        SettingsHeader("Can")
                    }
                }
                if person.username != app.me?.username, person.sessions > 0 {
                    Button { confirmingSignOut = true } label: {
                        Text(person.sessions == 1 ? "Sign out of their device" : "Sign out of all \(person.sessions) devices")
                            .font(.plex(.rowTitle))
                            .foregroundStyle(.danger)
                            .padding(.vertical, 12)
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                }
                if let problem {
                    Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
                }
            } else {
                LoadingState().titleRow()
            }
        }
        .confirmationDialog("Sign \(username.firstName) out?", isPresented: $confirmingSignOut, titleVisibility: .visible) {
            Button("Sign out", role: .destructive) {
                Task {
                    do {
                        cache.people = try await app.api { try await $0.signOutPerson(username) }
                        Haptics.success()
                    } catch {
                        problem = APIError.from(error).localizedDescription
                    }
                }
            }
        }
        .task {
            if cache.people == nil { cache.people = try? await app.api { try await $0.people() } }
        }
    }

    private func toggle(
        _ title: String, _ key: WritableKeyPath<Permissions, Bool>, _ person: Person, disabled: Bool = false
    ) -> some View {
        SettingsToggle(
            title: title,
            isOn: Binding(get: { person.permissions[keyPath: key] }, set: { on in
                var permissions = person.permissions
                permissions[keyPath: key] = on
                save(permissions)
            }),
            disabled: disabled
        )
        .flatListRow()
    }

    private func save(_ permissions: Permissions) {
        let name = username
        if var people = cache.people, let index = people.people.firstIndex(where: { $0.username == name }) {
            people.people[index].permissions = permissions
            cache.people = people
        }
        problem = nil
        Task {
            do {
                cache.people = try await app.api { try await $0.setPermissions(name, permissions) }
            } catch {
                Haptics.error()
                problem = APIError.from(error).localizedDescription
                cache.people = try? await app.api { try await $0.people() }
            }
        }
    }
}

// MARK: - Downloads (transfer limits) and Sharing

/// Loads `GET /sharing` and saves edits as a whole, like the web's draft-and-save panels.
@MainActor
@Observable
final class SharingDraft {
    var document: SharingDocument?
    var draft: [String: JSONValue] = [:]
    var error: String?
    var saving = false

    var dirty: Bool { document.map { $0.settings != draft } ?? false }

    func load(_ app: AppModel) async {
        do {
            let loaded = try await app.api { try await $0.sharing() }
            document = loaded
            draft = loaded.settings
            error = nil
        } catch {
            self.error = APIError.from(error).localizedDescription
        }
    }

    func save(_ app: AppModel) async {
        saving = true
        defer { saving = false }
        let settings = draft
        do {
            let saved = try await app.api { try await $0.saveSharing(settings) }
            document = saved
            draft = saved.settings
            error = nil
            Haptics.success()
        } catch {
            Haptics.error()
            self.error = APIError.from(error).localizedDescription
        }
    }

    func discard() { draft = document?.settings ?? [:] }

    func number(_ key: String) -> Binding<Int?> {
        Binding(get: { self.draft[key]?.int }, set: { self.draft[key] = $0.map { .int(Int64($0)) } ?? .null })
    }

    func flag(_ key: String) -> Binding<Bool> {
        Binding(get: { self.draft[key]?.bool ?? false }, set: { self.draft[key] = .bool($0) })
    }
}

/// Save and discard in the nav bar while there are changes.
private struct DraftToolbar: ViewModifier {
    var model: SharingDraft
    var app: AppModel

    func body(content: Content) -> some View {
        content.toolbar {
            if model.dirty {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Discard") { withAnimation { model.discard() } }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        Task { await model.save(app) }
                    } label: {
                        if model.saving { ProgressView() } else { Text("Save").fontWeight(.semibold) }
                    }
                    .buttonStyle(.glassProminent)
                    .tint(.brand)
                }
            }
        }
        .navigationBarBackButtonHidden(model.dirty)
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
                if model.document?.settings["schedule"].map({ $0 != .null }) == true {
                    WebSettingsLink(title: "Schedule", section: "transfers")
                }
                if let error = model.error {
                    Text(error).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
                }
            }
        }
        .modifier(DraftToolbar(model: model, app: app))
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
                    .padding(.vertical, 8)
                    .flatListRow()
                }
                Section {
                    SettingsNumberField(title: "Upload slots", value: model.number("slots"), placeholder: "4").flatListRow()
                    SettingsNumberField(title: "Files per person", value: model.number("queue_per_user"), placeholder: "200")
                        .flatListRow()
                    SettingsToggle(title: "Only share with people who share", isOn: model.flag("refuse_leechers")).flatListRow()
                    SettingsToggle(title: "Forward the port automatically", isOn: model.flag("upnp")).flatListRow()
                } header: {
                    SettingsHeader("Uploads")
                }
                WebSettingsLink(title: "Profile and blocked people", section: "sharing")
                if let error = model.error {
                    Text(error).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
                }
            }
        }
        .modifier(DraftToolbar(model: model, app: app))
        .task { await model.load(app) }
    }
}

// MARK: - Automation

struct AutomationSettingsView: View {
    @Environment(AppModel.self) private var app
    @State private var settings: AutomationSettings?
    @State private var error: String?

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
                .padding(.vertical, 6)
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
                    .padding(.vertical, 6)
                    .flatListRow()
                }
                SettingsToggle(title: "Download what it finds", isOn: binding(\.autoDownload, settings)).flatListRow()
            }
        }
        .animation(.smooth, value: settings?.qualityUpgrades)
        .task { await load() }
    }

    private func load() async {
        do {
            settings = try await app.api { try await $0.automation() }
        } catch {
            self.error = APIError.from(error).localizedDescription
        }
    }

    private func binding<T>(_ key: WritableKeyPath<AutomationSettings, T>, _ current: AutomationSettings) -> Binding<T> {
        Binding(get: { (settings ?? current)[keyPath: key] }, set: { value in
            var next = settings ?? current
            next[keyPath: key] = value
            settings = next
            let toSave = next
            Task {
                do {
                    settings = try await app.api { try await $0.setAutomation(toSave) }
                } catch {
                    Haptics.error()
                    self.error = APIError.from(error).localizedDescription
                    await load()
                }
            }
        })
    }
}

// MARK: - Library and imports

struct LibrarySettings: View {
    @Environment(AppModel.self) private var app
    @State private var options: ImportOptions?
    @State private var error: String?

    var body: some View {
        SettingsPage("Library and imports") {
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
                .padding(.vertical, 6)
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
                Section {
                    WebSettingsLink(title: "File naming", section: "library")
                    WebSettingsLink(title: "Library check", section: "library")
                } header: {
                    SettingsHeader("On the web")
                }
            }
        }
        .task { await load() }
    }

    private func load() async {
        do {
            options = try await app.api { try await $0.importOptions() }
        } catch {
            self.error = APIError.from(error).localizedDescription
        }
    }

    private func save(_ next: ImportOptions) {
        options = next
        Task {
            do {
                options = try await app.api { try await $0.setImportOptions(next) }
            } catch {
                Haptics.error()
                self.error = "Couldn't save."
                await load()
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

                Section {
                    beingFound.titleRow()
                } header: {
                    SettingsHeader("Being found")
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
            self.error = APIError.from(error).localizedDescription
        }
    }

    private func connection(_ title: String, _ icon: String, _ value: String, ok: Bool) -> some View {
        HStack(spacing: 14) {
            Image(systemName: icon)
                .font(.system(size: 17))
                .foregroundStyle(.inkSecondary)
                .frame(width: 26)
                .overlay(alignment: .bottomTrailing) {
                    Circle()
                        .fill(ok ? Color.statusGood : .inkTertiary)
                        .frame(width: 8, height: 8)
                        .overlay(Circle().stroke(.ground, lineWidth: 2))
                        .offset(x: 2, y: 2)
                }
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                Text(value).font(.plex(.footnote)).foregroundStyle(.inkSecondary).lineLimit(1)
            }
        }
        .padding(.vertical, 10)
        .flatListRow()
    }

    private var beingFound: some View {
        let status = app.soulseek
        let online = status?.state == .online
        let connecting = status?.state == .connecting || status?.state == .reconnecting
        return HStack(alignment: .top, spacing: Spacing.m) {
            MoonView(illumination: online ? 1 : connecting ? 0.35 : 0, size: 44, glow: online)
            VStack(alignment: .leading, spacing: 6) {
                Text(soulseekLine(status))
                    .font(.plex(.body))
                    .foregroundStyle(online || status == nil ? Color.ink : .danger)
                if online, let status { reachability(status) }
                if let ip = status?.publicIp {
                    Text("Soulseek sees you at \(ip)").font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                }
            }
        }
        .padding(.vertical, Spacing.s)
    }

    @ViewBuilder
    private func reachability(_ status: SoulseekStatus) -> some View {
        if let port = status.listenPort {
            if status.reachable {
                Text("Port \(port) is open: other users have connected directly.")
                    .font(.plex(.detail)).foregroundStyle(.statusGood)
            } else if mapping?.state == "mapped" {
                Text("Your router forwards port \(port)\(mapping?.externalIp.map { " at \($0)" } ?? ""). Nobody has connected in yet.")
                    .font(.plex(.detail)).foregroundStyle(.inkSecondary)
            } else {
                Text("Nobody has connected to port \(port) yet. Forward it on your router for more results.")
                    .font(.plex(.detail)).foregroundStyle(.inkSecondary)
            }
            if mapping?.state == "failed", let message = mapping?.message {
                Text("Port forwarding: \(message)").font(.plex(.footnote)).foregroundStyle(.danger)
            }
        } else {
            Text("delune isn't listening for other users.").font(.plex(.detail)).foregroundStyle(.inkSecondary)
        }
    }

    private func soulseekLine(_ status: SoulseekStatus?) -> String {
        guard let status else { return "Checking the server" }
        switch status.state {
        case .online: return "Connected to Soulseek as \(status.username ?? "you")"
        case .connecting: return "Connecting to Soulseek"
        case .reconnecting: return status.message ?? "Reconnecting to Soulseek"
        case .stopped: return status.message ?? "Soulseek stopped"
        case .notConfigured: return "Soulseek isn't set up"
        case .unknown: return "Checking the server"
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
                    HStack(spacing: 14) {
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
                    .padding(.vertical, 12)
                    .flatListRow()
                }
                WebSettingsLink(title: "Your own downloader", section: "sources")
            }
        }
        .task { await load() }
    }

    private func load() async {
        do {
            sources = try await app.api { try await $0.sources() }
        } catch {
            self.error = APIError.from(error).localizedDescription
        }
    }
}
