import CoreImage.CIFilterBuiltins
import PhotosUI
import SwiftUI
import UIKit

// Everyone's settings: account and devices, notifications, appearance, the server, pairing.

// MARK: - Account

/// Your photo and name, and how you like albums fetched.
struct AccountSettings: View {
    @Environment(AppModel.self) private var app
    @State private var photo: PhotosPickerItem?
    @State private var saving = false
    @State private var problem: String?
    @State private var lastfm: LastfmAccount?

    var body: some View {
        SettingsPage("Your account") {
            if let me = app.me {
                VStack(spacing: Spacing.s) {
                    AvatarView(username: me.username, version: me.avatar, size: 112)
                        .overlay {
                            if saving { InlineSpinner(.large) }
                        }
                    Text(me.mode == .open ? "delune" : me.username.firstName)
                        .plexStyle(.title)
                        .foregroundStyle(.ink)
                    if me.mode == .navidrome {
                        PhotosPicker(selection: $photo, matching: .images) {
                            Text(me.avatar == nil ? "Add photo" : "Change photo")
                                .font(.plex(.bodyMedium))
                                .foregroundStyle(.ink)
                        }
                        .buttonStyle(.glass)
                        .disabled(saving)
                    }
                    if let problem {
                        Text(problem).font(.plex(.footnote)).foregroundStyle(.danger)
                    }
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, Spacing.s)
                .titleRow()

                if me.permissions.download || me.permissions.request {
                    SourcePreferences()
                }

                if app.canExplore {
                    Section {
                        ListenBrainzRow().flatListRow()
                        if lastfm?.enabled == true {
                            LastfmRow(account: $lastfm).flatListRow()
                        }
                    } header: {
                        SettingsHeader("Scrobbling")
                    }
                }
            }
        }
        .onChange(of: photo) { _, item in
            guard let item else { return }
            Task { await upload(item) }
        }
        .task { lastfm = try? await app.api { try await $0.lastfm() } }
    }

    private func upload(_ item: PhotosPickerItem) async {
        saving = true
        problem = nil
        defer {
            saving = false
            photo = nil
        }
        guard let data = try? await item.loadTransferable(type: Data.self),
              let jpeg = ProfilePhoto.square(data) else {
            problem = "That photo couldn't be read"
            Haptics.error()
            return
        }
        do {
            _ = try await app.api { try await $0.setAvatar(jpeg) }
            await app.refreshSession()
            Haptics.success()
        } catch {
            problem = APIError.message(error)
            Haptics.error()
        }
    }
}

/// A photo as the server keeps profile pictures: a square from the middle, at most 512 points,
/// as a JPEG well under the server's 1 MB limit.
enum ProfilePhoto {
    static let side: CGFloat = 512

    static func square(_ data: Data) -> Data? {
        guard let image = UIImage(data: data) else { return nil }
        let size = image.size
        let crop = min(size.width, size.height)
        guard crop > 0 else { return nil }
        let out = min(side, crop)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let renderer = UIGraphicsImageRenderer(size: CGSize(width: out, height: out), format: format)
        let scale = out / crop
        let drawn = renderer.image { _ in
            // `draw(in:)` applies the photo's orientation.
            image.draw(in: CGRect(x: -(size.width - crop) / 2 * scale, y: -(size.height - crop) / 2 * scale,
                                  width: size.width * scale, height: size.height * scale))
        }
        return drawn.jpegData(compressionQuality: 0.88)
    }
}

// MARK: - Devices

/// Where you're signed in. Swipe one to sign it out, or sign out everywhere else.
struct DevicesSettings: View {
    @Environment(AppModel.self) private var app
    @State private var devices: [SessionDevice]?
    @State private var error: String?
    @State private var confirmingOthers = false

    private var others: [SessionDevice] { devices?.filter { !$0.current } ?? [] }

    var body: some View {
        SettingsPage("Devices") {
            if let devices {
                ForEach(devices) { device in
                    deviceRow(device)
                        .flatListRow()
                        .swipeActions(edge: .trailing) {
                            if !device.current {
                                Button(role: .destructive) { signOut(device) } label: {
                                    Label("Sign out", systemImage: "rectangle.portrait.and.arrow.right")
                                }
                            }
                        }
                }
                if !others.isEmpty {
                    Button(role: .destructive) { confirmingOthers = true } label: {
                        Text("Sign out everywhere else")
                            .font(.plex(.bodyMedium))
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.glass)
                    .tint(.danger)
                    .padding(.top, Spacing.l)
                    .titleRow()
                }
            } else if let error {
                ErrorState(error) { Task { await load() } }.titleRow()
            } else {
                LoadingState(inList: true).titleRow()
            }
        }
        .confirmationDialog("Sign out of \(Format.plural(others.count, "other device"))?", isPresented: $confirmingOthers,
                            titleVisibility: .visible) {
            Button("Sign out", role: .destructive) {
                Task {
                    do {
                        devices = try await app.api { try await $0.signOutOtherDevices() }
                        Haptics.success()
                    } catch {
                        Haptics.error()
                        self.error = APIError.message(error)
                    }
                }
            }
        }
        .task { await load() }
        // A device signed out from elsewhere leaves the list.
        .onTopic(["session"]) { await load() }
    }

    private func load() async {
        guard app.me?.mode == .navidrome else { return }
        do {
            devices = try await app.api { try await $0.devices() }
            error = nil
        } catch {
            self.error = APIError.message(error)
        }
    }

    /// Like any delete: the row goes at once and comes back if the server says no.
    private func signOut(_ device: SessionDevice) {
        let id = device.id
        let before = devices
        Task {
            var fresh: [SessionDevice]?
            await Removals.shared.run(
                "Couldn't sign it out", id: "device-\(id)",
                take: { devices?.removeAll { $0.id == id } },
                putBack: { devices = before }
            ) {
                fresh = try await app.api { try await $0.signOutDevice(id) }
            }
            if let fresh { devices = fresh }
        }
    }

    private func deviceRow(_ device: SessionDevice) -> some View {
        HStack(spacing: Spacing.s) {
            Image(systemName: symbol(device.device))
                .font(.glyph(.headline))
                .foregroundStyle(device.current ? Color.ink : .inkSecondary)
                .frame(width: 26)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(device.device).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                Text(device.current ? "This iPhone" : When.short(device.lastSeen))
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
            }
        }
        .padding(.vertical, Spacing.xs)
    }

    private func symbol(_ device: String) -> String {
        let name = device.lowercased()
        if name.contains("iphone") { return "iphone" }
        if name.contains("ipad") { return "ipad" }
        if name.contains("mac") || name.contains("linux") || name.contains("windows") { return "laptopcomputer" }
        return "desktopcomputer"
    }
}

// MARK: - Notifications

struct NotificationSettings: View {
    @Environment(AppModel.self) private var app
    @State private var push = PushManager.shared
    @State private var weekly: Bool?
    @State private var settings: AlertSettings?
    @State private var loadFailed: String?
    /// Which field is saving, and when each last landed, for its tick.
    @State private var saving: String?
    @State private var savedAt: [String: Date] = [:]
    @State private var testing = false
    @State private var results: [AlertTestResult]?
    @State private var problem: String?
    /// The change that failed, for Try again.
    @State private var failed: (() -> Void)?

    var body: some View {
        SettingsPage("Notifications") {
            Section {
                SettingsToggle(
                    title: "Notifications on this iPhone",
                    isOn: Binding(get: { push.enabled }, set: { on in Task { await push.setEnabled(on) } })
                )
                .flatListRow()
                if push.enabled, push.authorization == .denied {
                    Button {
                        if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                    } label: {
                        SettingsLabel(title: "Allow in iOS Settings", systemImage: "gear", tint: .warning)
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                }
                if let weekly {
                    SettingsToggle(
                        title: "Weekly digest",
                        isOn: Binding(get: { weekly }, set: { on in setWeekly(on) })
                    )
                    .flatListRow()
                }
            }

            if let settings {
                Section {
                    ForEach(NotificationKind.allCases.filter { kind in
                        kind.settingLabel != nil && (kind != .requestNew || app.canApprove)
                    }) { kind in
                        SettingsToggle(
                            title: kind.settingLabel ?? kind.rawValue,
                            isOn: Binding(
                                get: { !settings.muted.contains(kind.rawValue) },
                                set: { on in setMuted(kind, !on) })
                        )
                        .flatListRow()
                    }
                } header: {
                    SettingsHeader("What to send")
                }

                Section {
                    field("ntfy topic", key: "ntfy", value: settings.ntfy ?? "", placeholder: "https://ntfy.sh/your-topic")
                    field("Discord webhook", key: "discord", value: settings.discord ?? "",
                          placeholder: "https://discord.com/api/webhooks/…")
                    HStack(spacing: Spacing.xs) {
                        Button(action: test) {
                            Group { if testing { InlineSpinner() } else { Text("Send a test") } }
                                .font(.plex(.bodyMedium))
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.glass)
                        .disabled(testing || saving != nil)
                    }
                    .controlSize(.large)
                    .padding(.vertical, Spacing.xs)
                    .titleRow()
                    if let results {
                        if results.isEmpty {
                            Text("Nothing to send to yet").font(.plex(.footnote)).foregroundStyle(.inkSecondary).titleRow()
                        }
                        ForEach(results) { result in
                            Label("\(result.channel), \(result.message)", systemImage: result.ok ? "checkmark" : "xmark")
                                .font(.plex(.footnote))
                                .foregroundStyle(result.ok ? Color.statusGood : .danger)
                                .titleRow()
                        }
                    }
                } header: {
                    SettingsHeader("Elsewhere")
                }
            }
            if settings == nil {
                if let loadFailed {
                    ErrorState(loadFailed) { Task { await loadSettings() } }.titleRow()
                } else {
                    LoadingState(count: 4, inList: true).titleRow()
                }
            }
            if let problem {
                SaveErrorRow(message: problem, retry: failed).titleRow()
            }
        }
        .task {
            await push.refreshAuthorization()
            weekly = try? await app.api { try await $0.weeklyDigest() }
            await loadSettings()
        }
    }

    private func loadSettings() async {
        do {
            settings = try await app.api { try await $0.alertSettings() }
            loadFailed = nil
        } catch {
            if settings == nil { loadFailed = APIError.message(error) }
        }
    }

    private func field(_ title: String, key: String, value: String, placeholder: String) -> some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            Text(title).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            HStack(spacing: Spacing.xs) {
                CommitTextField(placeholder, value: value) { typed in
                    guard let settings else { return }
                    var update = AlertSettingsUpdate(ntfy: settings.ntfy, discord: settings.discord, muted: settings.muted)
                    if key == "ntfy" { update.ntfy = typed } else { update.discord = typed }
                    save(update, key: key)
                }
                .keyboardType(.URL)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .deluneField(height: 44)
                SavedTick(at: savedAt[key], saving: saving == key)
            }
        }
        .padding(.vertical, Spacing.xxs)
        .titleRow()
    }

    private func setMuted(_ kind: NotificationKind, _ muted: Bool) {
        guard var next = settings else { return }
        next.muted.removeAll { $0 == kind.rawValue }
        if muted { next.muted.append(kind.rawValue) }
        save(AlertSettingsUpdate(ntfy: next.ntfy, discord: next.discord, muted: next.muted), key: "muted", showing: next)
    }

    private func setWeekly(_ on: Bool) {
        let before = weekly
        weekly = on
        problem = nil
        Task {
            do {
                try await app.api { try await $0.setWeeklyDigest(on) }
            } catch {
                weekly = before
                Haptics.error()
                problem = APIError.message(error)
                failed = { setWeekly(on) }
            }
        }
    }

    /// One change, shown at once (`showing`) and sent now; a refusal puts the old settings back
    /// and leaves the reason with Try again.
    private func save(_ update: AlertSettingsUpdate, key: String, showing: AlertSettings? = nil) {
        let before = settings
        if let showing { settings = showing }
        saving = key
        problem = nil
        Task {
            do {
                settings = try await app.api { try await $0.saveAlertSettings(update) }
                savedAt[key] = .now
            } catch {
                settings = before
                Haptics.error()
                problem = APIError.message(error)
                failed = { save(update, key: key, showing: showing) }
            }
            if saving == key { saving = nil }
        }
    }

    private func test() {
        testing = true
        problem = nil
        Task {
            defer { testing = false }
            do {
                results = try await app.api { try await $0.testAlerts() }
                Haptics.success()
            } catch {
                Haptics.error()
                problem = APIError.from(error).localizedDescription
            }
        }
    }
}

// MARK: - Appearance

struct AppearanceSettings: View {
    @Environment(AppModel.self) private var app
    @State private var problem: String?

    private var choice: AppearanceChoice { Look.shared.choice }

    var body: some View {
        SettingsPage("Appearance") {
            Section {
                ForEach(ThemeChoice.allCases) { theme in
                    Button { set(AppearanceChoice(theme: theme, accent: choice.accent)) } label: {
                        HStack(spacing: Spacing.s) {
                            swatch(theme)
                            Text(theme.label).font(.plex(.rowTitle)).foregroundStyle(.ink)
                            Spacer()
                            if choice.theme == theme {
                                Image(systemName: "checkmark").font(.glyph(.body, weight: .semibold)).foregroundStyle(.brand)
                            }
                        }
                        .padding(.vertical, Spacing.xs)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(choice.theme == theme ? .isSelected : [])
                    .flatListRow()
                }
            } header: {
                SettingsHeader("Theme")
            }

            Section {
                HStack(spacing: 0) {
                    ForEach(AccentChoice.allCases) { accent in
                        Button { set(AppearanceChoice(theme: choice.theme, accent: accent)) } label: {
                            VStack(spacing: Spacing.xxs) {
                                Circle()
                                    .fill(accent.tone.color)
                                    .frame(width: 34, height: 34)
                                    .overlay(
                                        Circle().strokeBorder(.ink, lineWidth: choice.accent == accent ? 2.5 : 0)
                                            .padding(-5) // spacing: the ring sits outside the swatch
                                    )
                                Text(accent.label)
                                    .font(.plex(.footnote))
                                    .foregroundStyle(choice.accent == accent ? Color.ink : .inkSecondary)
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, Spacing.s)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(accent.label)
                        .accessibilityAddTraits(choice.accent == accent ? .isSelected : [])
                    }
                }
                .titleRow()
            } header: {
                SettingsHeader("Accent")
            }
            if let problem {
                Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
            }
        }
    }

    /// The theme's own ground and surface, whatever the app is showing now.
    private func swatch(_ theme: ThemeChoice) -> some View {
        HStack(spacing: 0) {
            Color(hex: theme.swatch.0) // colour: swatch
            Color(hex: theme.swatch.1).frame(width: 14) // colour: swatch
        }
        .frame(width: 40, height: 28)
        .overlay(alignment: .bottomTrailing) {
            let tone = choice.accent.tone
            Circle().fill(Color(hex: theme == .blueHour ? tone.light : tone.dark)).frame(width: 7, height: 7).padding(Spacing.xxs) // colour: swatch
        }
        .clipShape(RoundedRectangle(cornerRadius: Radius.md, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: Radius.md, style: .continuous).strokeBorder(.hairline))
    }

    private func set(_ next: AppearanceChoice) {
        guard next != choice else { return }
        problem = nil
        Haptics.impact()
        Task {
            do {
                try await app.setAppearance(next)
            } catch {
                problem = APIError.from(error).localizedDescription
            }
        }
    }
}

// MARK: - Server

struct ServerSettings: View {
    @Environment(AppModel.self) private var app
    @State private var health: Health?

    private var address: String { DemoMode.isOn ? "https://music.example.com" : (Store.server?.absoluteString ?? "") }

    var body: some View {
        SettingsPage("Server") {
            SettingsValue(title: "Address", value: address).flatListRow()
            SettingsValue(
                title: "Connection", value: app.connection.showsBanner ? "Can't reach it" : "Connected",
                valueColor: app.connection.showsBanner ? .danger : .statusGood
            )
            .flatListRow()
            if let health { SettingsValue(title: "delune", value: health.version).flatListRow() }
            if app.canSoulseek, let soulseek = app.soulseek {
                SettingsValue(title: "Soulseek", value: soulseek.summary, valueColor: soulseekColor(soulseek.state)).flatListRow()
            }
            if let url = SettingsWeb.url("") {
                Link(destination: url) {
                    SettingsLabel(title: "Open in Safari", systemImage: "safari", tint: .brand)
                }
                .flatListRow()
            }
            if let me = app.me, let access = PeopleRules.serverAccess(me) {
                ServerAddressRows(access: access)
            }
            Section {
                Button { Task { await app.startPairing() } } label: {
                    SettingsLabel(title: "Switch server", systemImage: "arrow.left.arrow.right")
                }
                .buttonStyle(.plain)
                .flatListRow()
            } header: {
                SettingsHeader("This iPhone")
            }
        }
        .task { health = try? await app.api { try await $0.health() } }
    }

    private func soulseekColor(_ state: SoulseekState) -> Color {
        switch state {
        case .online: .statusGood
        case .connecting, .reconnecting, .unknown: .statusWait
        case .stopped, .notConfigured: .statusBad
        }
    }
}

// MARK: - Pair a phone

/// A one-time code for another phone: a QR it scans, or the code typed in.
struct PairPhoneSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var code: PairCode?
    @State private var address = ""
    @State private var problem: String?
    @State private var working = false
    @State private var copied = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: Spacing.l) {
                    TimelineView(.periodic(from: .now, by: 1)) { context in
                        let left = code.map { Int($0.expiresAt) - Int(context.date.timeIntervalSince1970) } ?? 0
                        VStack(spacing: Spacing.l) {
                            qr(expired: code != nil && left <= 0)
                            if let code, left > 0 {
                                HStack(alignment: .firstTextBaseline, spacing: Spacing.s) {
                                    Text(code.code)
                                        .font(.mono(.title, weight: .semibold))
                                        .tracking(3)
                                        .foregroundStyle(.ink)
                                        .textSelection(.enabled)
                                    Text(String(format: "%d:%02d", left / 60, left % 60))
                                        .font(.plex(.detail))
                                        .monospacedDigit()
                                        .foregroundStyle(.inkSecondary)
                                }
                            }
                        }
                    }
                    if let problem {
                        Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).multilineTextAlignment(.center)
                    }
                    HStack(spacing: Spacing.xs) {
                        TextField("https://music.example.com", text: $address)
                            .keyboardType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .deluneField(height: 46)
                        if let code, address == code.server {
                            Button {
                                UIPasteboard.general.string = code.link
                                Haptics.success()
                                copied = true
                                Task {
                                    try? await Task.sleep(for: .seconds(1.5))
                                    copied = false
                                }
                            } label: {
                                Image(systemName: copied ? "checkmark" : "doc.on.doc").frame(width: 22, height: 22)
                            }
                            .buttonStyle(.glass)
                            .buttonBorderShape(.circle)
                            .controlSize(.large)
                            .accessibilityLabel("Copy link")
                        } else {
                            Button("Use") { make(server: address) }
                                .font(.plex(.bodyMedium))
                                .buttonStyle(.glass)
                                .controlSize(.large)
                                .disabled(address.isEmpty || working)
                        }
                    }
                }
                .padding(.horizontal, Spacing.page)
                .padding(.top, Spacing.s)
            }
            .nightSky()
            .navigationTitle("Pair a phone")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Close", systemImage: "xmark") { dismiss() }
                }
            }
        }
        .task { make(server: nil) }
    }

    private func qr(expired: Bool) -> some View {
        ZStack {
            RoundedRectangle(cornerRadius: Radius.xxl, style: .continuous)
                .fill(code == nil ? Color.washMuted : .white)
            if let code, let image = Self.qrImage(code.link) {
                Image(uiImage: image)
                    .interpolation(.none)
                    .resizable()
                    .scaledToFit()
                    .padding(Spacing.l)
                    .opacity(expired ? 0.1 : 1)
                    .blur(radius: expired ? 6 : 0)
            } else {
                // The code's own square breathes until it's drawn.
                RoundedRectangle(cornerRadius: Radius.xxl, style: .continuous)
                    .fill(Color.washMuted)
                    .skeletonPulse()
            }
            if expired {
                Button { make(server: code?.server) } label: {
                    Label("New code", systemImage: "arrow.clockwise")
                        .font(.plex(.rowTitle, weight: .semibold))
                        .foregroundStyle(.black)
                }
                .buttonStyle(.plain)
            }
        }
        .frame(maxWidth: 280)
        .aspectRatio(1, contentMode: .fit)
        .shadow(color: .black.opacity(0.4), radius: 24, y: 12)
        .animation(.smooth, value: expired)
    }

    private func make(server: String?) {
        working = true
        problem = nil
        let server = server?.trimmingCharacters(in: .whitespaces)
        Task {
            defer { working = false }
            do {
                let made = try await app.api { try await $0.pairCode(server: server?.isEmpty == false ? server : nil) }
                code = made
                address = made.server
                Haptics.impact()
            } catch {
                Haptics.error()
                problem = APIError.message(error)
            }
        }
    }

    /// The pairing link as a crisp QR code, drawn on the phone.
    static func qrImage(_ text: String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let output = filter.outputImage?.transformed(by: CGAffineTransform(scaleX: 12, y: 12)),
              let cg = CIContext().createCGImage(output, from: output.extent)
        else { return nil }
        return UIImage(cgImage: cg)
    }
}

// MARK: - Quality and sources

/// The quality you'd rather have, and where delune looks for it, in order: drag to reorder, a switch
/// each, at least one on. Saved to your account; a refusal shows the server's reason.
struct SourcePreferences: View {
    @Environment(AppModel.self) private var app
    @State private var problem: String?

    private var preferences: Preferences { app.me?.preferences ?? Preferences() }
    private var sources: [SourceChoice] { preferences.sources ?? [] }

    var body: some View {
        Section {
            HStack {
                Text("Quality").font(.plex(.rowTitle)).foregroundStyle(.ink)
                Spacer(minLength: Spacing.m)
                Picker("Quality", selection: Binding(
                    get: { preferences.quality ?? .lossless },
                    set: { quality in update { $0.quality = quality } }
                )) {
                    ForEach(MinQuality.allCases) { Text($0.label).tag($0) }
                }
                .pickerStyle(.menu)
                .labelsHidden()
                .tint(.inkSecondary)
                .font(.plex(.detail))
            }
            .padding(.vertical, Spacing.xs)
            .flatListRow()
            if sources.isEmpty, let problem {
                Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).flatListRow()
            }
        } header: {
            SettingsHeader("Getting albums")
        }

        if !sources.isEmpty {
            Section {
                ForEach(sources) { choice in
                    let lastOn = choice.enabled && sources.filter(\.enabled).count == 1
                    HStack(spacing: Spacing.s) {
                        Image(systemName: "line.3.horizontal")
                            .font(.glyph(.body, weight: .medium))
                            .foregroundStyle(.inkTertiary)
                            .frame(width: 26)
                            .accessibilityHidden(true)
                        Toggle(isOn: Binding(get: { choice.enabled }, set: { on in
                            update { prefs in
                                prefs.sources = sources.map { $0.source == choice.source ? SourceChoice(source: $0.source, enabled: on) : $0 }
                            }
                        })) {
                            Text(choice.label)
                                .font(.plex(.rowTitle))
                                .foregroundStyle(choice.enabled ? Color.ink : .inkSecondary)
                        }
                        .tint(.brand)
                        .disabled(lastOn)
                    }
                    .padding(.vertical, Spacing.xs)
                    .flatListRow()
                }
                .onMove { from, to in
                    var next = sources
                    next.move(fromOffsets: from, toOffset: to)
                    update { $0.sources = next }
                }
                if let problem {
                    Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).flatListRow()
                }
            } header: {
                SettingsHeader("Sources")
            }
        }
    }

    private func update(_ change: (inout Preferences) -> Void) {
        var next = preferences
        change(&next)
        problem = nil
        Haptics.impact()
        Task {
            do {
                try await app.setPreferences(next)
            } catch {
                Haptics.error()
                problem = APIError.message(error)
            }
        }
    }
}
