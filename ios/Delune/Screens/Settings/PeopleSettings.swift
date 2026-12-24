import SwiftUI

// People (for viewers with `people`): everyone in Navidrome, one screen each with a role, the nine
// switches and two limits, and what new members get. Controls show only where the server would
// allow the change (PeopleRules); the server still checks every one.

/// The people list and the server's addresses, shared by People, each person and the sheets, so a
/// change shows everywhere.
@MainActor
@Observable
final class PeopleCache {
    @OnePerLaunch static var shared = PeopleCache()
    var people: People?
    var addresses: ServerAddresses?

    func person(_ username: String) -> Person? { people?.people.first { $0.username == username } }

    func load(_ app: AppModel) async throws {
        var fresh = try await app.api { try await $0.people() }
        // Someone being removed stays gone while their Undo is up.
        fresh.people.removeAll { !Removals.shared.keeps("person-\($0.username)") }
        people = fresh
    }

    /// Mail's delete for a person: they leave the list at once with Undo, and Navidrome hears when
    /// the toast goes.
    func remove(_ person: Person, app: AppModel) {
        let name = person.username
        let before = people
        Removals.shared.runWithUndo(
            "Removed \(person.firstName)", id: "person-\(name)",
            take: { people?.people.removeAll { $0.username == name } },
            putBack: { [weak self] in self?.people = before }
        ) {
            _ = try await app.api { try await $0.removePerson(name) }
        } then: { [weak self] in
            try? await self?.load(app)
        }
    }

    /// For the share text. Anyone who sees People may read them; quiet when they can't.
    func loadAddresses(_ app: AppModel) async {
        if let fresh = try? await app.api({ try await $0.serverAddresses() }) { addresses = fresh }
    }
}

// MARK: - People

struct PeopleSettings: View {
    @Environment(AppModel.self) private var app
    @State private var cache = PeopleCache.shared
    @State private var error: APIError?
    /// Why "Imports need approval" snapped back, under it.
    @State private var approvalError: String?
    /// Invite, pushed. Not in Profile's path: what's typed (a password) goes when Profile closes.
    @State private var inviting = false
    @State private var demoOpened = false

    var body: some View {
        SettingsPage("People") {
            if app.me?.mode == .open {
                Text("Navidrome not connected")
                    .font(.plex(.rowTitle, weight: .regular))
                    .foregroundStyle(.inkSecondary)
                    .titleRow()
            } else {
                SettingsLoad(value: cache.people, error: nil, failure: error, retry: { Task { await load() } }) { people in
                    // The people first; what someone new gets comes after.
                    ForEach(people.people) { person in
                        NavigationLink(value: SettingsRoute.person(person.username)) {
                            PersonRow(person: person)
                        }
                        .flatListRow()
                    }
                    Section {
                        NavigationLink(value: SettingsRoute.memberDefaults) {
                            SettingsLabel(title: "New members", systemImage: "person.badge.plus",
                                          value: (people.defaults ?? .standard).role.label)
                        }
                        .flatListRow()
                        if app.canSettings {
                            SettingsToggle(
                                title: "Imports need approval",
                                isOn: Binding(get: { people.requireApproval }, set: { on in setApproval(on) })
                            )
                            .flatListRow()
                            if let approvalError { SaveErrorRow(message: approvalError).flatListRow() }
                        }
                    } header: {
                        SettingsHeader("Everyone")
                    }
                }
            }
        }
        .toolbar {
            if let me = app.me, PeopleRules.mayInvite(me) {
                ToolbarItem(placement: .topBarTrailing) {
                    Button { inviting = true } label: { Image(systemName: "plus") }
                        .accessibilityLabel("Invite")
                }
            }
        }
        .navigationDestination(isPresented: $inviting) { InvitePage() }
        .task {
            if !demoOpened, DemoMode.screen == .invite || DemoMode.screen == .inviteDone {
                demoOpened = true
                inviting = true
            }
            await load()
        }
        .onTopic(["people"]) { await load() }
    }

    private func load() async {
        do {
            try await cache.load(app)
            error = nil
        } catch {
            let failed = APIError.from(error)
            if !failed.isCancelled, cache.people == nil { self.error = failed }
        }
    }

    /// Live: the switch moves now and snaps back, with why under it, if the server says no.
    private func setApproval(_ on: Bool) {
        let before = cache.people?.requireApproval
        cache.people?.requireApproval = on
        approvalError = nil
        Task {
            do {
                cache.people = try await app.api { try await $0.setRequireApproval(on) }
            } catch {
                Haptics.error()
                if let before { cache.people?.requireApproval = before }
                withAnimation(.smooth) { approvalError = APIError.message(error) }
            }
        }
    }
}

private struct PersonRow: View {
    let person: Person

    var body: some View {
        HStack(spacing: Spacing.s) {
            AvatarView(username: person.username, version: person.avatar, size: AvatarSize.row)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(person.firstName).font(.plex(.rowTitle)).foregroundStyle(.ink)
                Text(person.line).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
            }
        }
        .padding(.vertical, Spacing.xs)
    }
}

// MARK: - One person

struct PersonSettings: View {
    let username: String
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var cache = PeopleCache.shared
    @State private var problem: String?
    @State private var busy = false
    @State private var confirm: Confirm?
    /// The change that failed, for Try again.
    @State private var lastChange: (@Sendable (any DeluneAPI, String) async throws -> People)?
    /// Reset password, pushed; like Invite, kept out of Profile's path.
    @State private var resetting = false
    @State private var demoOpened = false

    /// Only what can't be put back asks first. A role change shows at once with Undo instead.
    private enum Confirm: Identifiable {
        case signOut, remove
        var id: String {
            switch self {
            case .signOut: "sign-out"
            case .remove: "remove"
            }
        }
    }

    private var person: Person? { cache.person(username) }

    var body: some View {
        SettingsPage(person?.firstName ?? username.firstName) {
            if let person, let me = app.me {
                content(person, me)
            } else if let problem {
                ErrorState(problem, retry: { Task { await reload() } }).titleRow()
            } else {
                LoadingState(inList: true).titleRow()
            }
        }
        .confirmationDialog(confirmTitle, isPresented: Binding(get: { confirm != nil }, set: { if !$0 { confirm = nil } }),
                            titleVisibility: .visible, presenting: confirm) { choice in
            switch choice {
            case .signOut:
                Button("Sign out", role: .destructive) { run { try await $0.signOutPerson($1) } }
            case .remove:
                Button("Remove", role: .destructive) { remove() }
            }
        } message: { choice in
            if case .remove = choice { Text("They lose access to this server.") }
        }
        .navigationDestination(isPresented: $resetting) {
            if let person { ResetPasswordPage(person: person) }
        }
        .task {
            if cache.people == nil { await reload() }
            if !demoOpened, DemoMode.screen == .resetPassword {
                demoOpened = true
                resetting = true
            }
        }
        .onTopic(["people"]) { await reload() }
        .reloadOnReconnect(failed: person == nil && problem != nil) { Task { await reload() } }
    }

    private var confirmTitle: String {
        let name = person?.firstName ?? username.firstName
        switch confirm {
        case .signOut: return "Sign \(name) out everywhere?"
        case .remove: return "Remove \(name)?"
        case nil: return ""
        }
    }

    @ViewBuilder
    private func content(_ person: Person, _ me: Me) -> some View {
        let editable = PeopleRules.mayEdit(me, person)
        let adminControl = PeopleRules.mayChangeAdmin(me, person)

        // Their photo on the leading edge with who they are beside it, like the top of an Apple
        // Account page: the page title already says their name, so nothing is centred twice.
        HStack(spacing: Spacing.m) {
            AvatarView(username: person.username, version: person.avatar, size: 72)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(person.username).plexStyle(.headline).foregroundStyle(.ink).lineLimit(1)
                Text(person.lastLogin == 0 ? "Not signed in yet" : "Signed in \(When.short(person.lastLogin))")
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, Spacing.xs)
        .accessibilityElement(children: .combine)
        .titleRow()

        RolePicker(
            current: person.currentRole,
            choices: roleChoices(person, me, adminControl: adminControl),
            disabled: busy || !(editable || adminControl),
            pick: { pick($0, person) }
        )
        .padding(.vertical, Spacing.xs)
        .titleRow()

        if app.canPeople || app.canSettings {
            PersonStorageRow(username: person.username).flatListRow()
        }

        if !person.admin {
            Section {
                LimitRows(
                    quota: person.quota ?? .none, editable: editable, today: person.albumsToday, active: person.active,
                    save: { quota in run { try await $0.setQuota($1, quota) } }
                )
            } header: {
                SettingsHeader("Limits")
            }
        }

        Section {
            ForEach(PermissionKey.allCases) { key in
                SettingsToggle(
                    title: key.label,
                    isOn: Binding(get: { person.permissions[keyPath: key.keyPath] }, set: { on in
                        var next = person.permissions
                        next[keyPath: key.keyPath] = on
                        save(next)
                    }),
                    disabled: busy || !editable || !PeopleRules.mayGrant(me, key)
                        || (key == .skipApproval && cache.people?.requireApproval == false)
                )
                .flatListRow()
            }
        } header: {
            SettingsHeader("\(person.firstName) can")
        }

        let canReset = PeopleRules.mayResetPassword(me, person)
        let canSignOut = person.sessions > 0 && person.username != me.username && (me.admin || editable)
        if canReset || canSignOut || adminControl {
            Section {
                if canReset {
                    Button { resetting = true } label: {
                        SettingsLabel(title: "Reset password", systemImage: "key")
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                }
                if canSignOut {
                    Button { confirm = .signOut } label: {
                        SettingsLabel(title: "Sign out everywhere", systemImage: "rectangle.portrait.and.arrow.right")
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                }
                if adminControl {
                    Button { confirm = .remove } label: {
                        SettingsLabel(title: "Remove from Navidrome", systemImage: "person.badge.minus", tint: .danger)
                            .foregroundStyle(.danger)
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                }
            } header: {
                Color.clear.frame(height: Spacing.m).listRowInsets(EdgeInsets())
            }
        }

    }

    /// Back to People first, so the row is seen leaving with its Undo.
    private func remove() {
        guard let person else { return }
        dismiss()
        let app = app
        Task {
            try? await Task.sleep(for: Removals.afterTransition)
            PeopleCache.shared.remove(person, app: app)
        }
    }

    private func roleChoices(_ person: Person, _ me: Me, adminControl: Bool) -> [Role] {
        var roles: [Role] = []
        if !PeopleRules.mayEdit(me, person) && !adminControl {
            // Read-only: the whole scale, greyed, so the current role reads in context.
            roles = [.admin] + Role.presets
            if !roles.contains(person.currentRole) { roles.append(person.currentRole) }
            return roles
        }
        if person.admin || adminControl { roles.append(.admin) }
        roles += Role.presets.filter { person.admin || PeopleRules.mayPick(me, from: person.permissions, to: $0) }
        if !roles.contains(person.currentRole) { roles.append(person.currentRole) }
        return roles
    }

    private func pick(_ role: Role, _ person: Person) {
        guard role != person.currentRole, role != .custom else { return }
        if role == .admin || person.admin {
            changeAdmin(to: role, person)
        } else {
            run { try await $0.setRole($1, role) }
        }
    }

    /// Making someone an admin, or no longer one: it shows now with Undo, and Navidrome only hears
    /// once the toast goes without Undo, so an admin is never granted by a stray tap.
    private func changeAdmin(to role: Role, _ person: Person) {
        let name = person.username
        let before = cache.people
        let message = role == .admin ? "\(person.firstName) is an admin" : "\(person.firstName) is a \(role.label.lowercased())"
        let app = app
        Toasts.shared.undoable(
            message,
            apply: {
                guard var people = cache.people, let i = people.people.firstIndex(where: { $0.username == name }) else { return }
                people.people[i].admin = role == .admin
                people.people[i].role = role
                if let granted = role.permissions { people.people[i].permissions = granted }
                cache.people = people
            },
            revert: { PeopleCache.shared.people = before },
            commit: {
                PeopleCache.shared.people = try await app.api { api in
                    if role == .admin { return try await api.setNavidromeAdmin(name, true) }
                    _ = try await api.setNavidromeAdmin(name, false)
                    return try await api.setRole(name, role)
                }
            }
        )
    }

    private func save(_ permissions: Permissions) {
        if var people = cache.people, let i = people.people.firstIndex(where: { $0.username == username }) {
            people.people[i].permissions = permissions
            people.people[i].role = Role.of(admin: false, permissions)
            cache.people = people
        }
        run { try await $0.setPermissions($1, permissions) }
    }

    /// One change: the server's answer replaces the list; a refusal says why and reloads.
    private func run(
        _ change: @escaping @Sendable (any DeluneAPI, String) async throws -> People, then: @escaping () -> Void = {}
    ) {
        let name = username
        problem = nil
        lastChange = change
        busy = true
        Task {
            defer { busy = false }
            do {
                // Silent: the control already shows the change.
                cache.people = try await app.api { try await change($0, name) }
                then()
            } catch {
                // The control snaps back; the reason shows over wherever the page is scrolled.
                let why = APIError.message(error)
                let retry: (() -> Void)? = lastChange.map { change in { run(change) } }
                if let retry {
                    Toasts.shared.show(why, tone: .error, action: ("Try again", retry))
                    Haptics.error()
                } else {
                    Toasts.shared.error(why)
                }
                try? await cache.load(app)
            }
        }
    }

    private func reload() async {
        do {
            try await cache.load(app)
        } catch {
            problem = APIError.message(error)
        }
    }
}

// MARK: - New members

struct MemberDefaultsSettings: View {
    @Environment(AppModel.self) private var app
    @State private var cache = PeopleCache.shared
    @State private var busy = false

    private var defaults: MemberDefaults { cache.people?.defaults ?? .standard }

    var body: some View {
        SettingsPage("New members") {
            if let me = app.me {
                let current = defaults
                RolePicker(
                    current: current.role,
                    choices: Role.presets.filter { PeopleRules.mayPick(me, from: current.permissions, to: $0) }
                        + (Role.presets.contains(current.role) ? [] : [current.role]),
                    disabled: busy || !me.permissions.people,
                    pick: { role in
                        guard role != current.role, role != .custom else { return }
                        save(MemberDefaultsUpdate(role: role, permissions: nil, quota: current.quota))
                    }
                )
                .padding(.vertical, Spacing.xs)
                .titleRow()

                Section {
                    ForEach(PermissionKey.allCases) { key in
                        SettingsToggle(
                            title: key.label,
                            isOn: Binding(get: { current.permissions[keyPath: key.keyPath] }, set: { on in
                                var next = current.permissions
                                next[keyPath: key.keyPath] = on
                                save(MemberDefaultsUpdate(role: nil, permissions: next, quota: current.quota))
                            }),
                            disabled: busy || !me.permissions.people || !PeopleRules.mayGrant(me, key)
                        )
                        .flatListRow()
                    }
                } header: {
                    SettingsHeader("They can")
                }

                Section {
                    LimitRows(quota: current.quota, editable: me.permissions.people) { quota in
                        let role = Role.presets.contains(current.role) ? current.role : nil
                        save(MemberDefaultsUpdate(role: role, permissions: role == nil ? current.permissions : nil, quota: quota))
                    }
                } header: {
                    SettingsHeader("Limits")
                }

            }
        }
        .task { if cache.people == nil { try? await cache.load(app) } }
    }

    private func save(_ update: MemberDefaultsUpdate) {
        busy = true
        Task {
            defer { busy = false }
            do {
                let next = try await app.api { try await $0.setMemberDefaults(update) }
                cache.people?.defaults = next
            } catch {
                // The control snaps back; the reason shows over wherever the page is scrolled.
                Haptics.error()
                Toasts.shared.show(APIError.message(error), tone: .error, action: ("Try again", { save(update) }))
                try? await cache.load(app)
            }
        }
    }
}

// MARK: - Shared controls

/// Admin, Manager, Member, Listener as one segmented control; Custom shows only while it applies.
struct RolePicker: View {
    let current: Role
    let choices: [Role]
    var disabled = false
    let pick: (Role) -> Void

    var body: some View {
        Picker("Role", selection: Binding(get: { current }, set: { pick($0) })) {
            ForEach(choices) { role in
                Text(role.label).tag(role)
            }
        }
        .pickerStyle(.segmented)
        .disabled(disabled)
        .sensoryFeedback(.selection, trigger: current)
    }
}

/// "5 a day" and "2 at once", each with − and + and a way back to no limit. Steps save after a
/// short pause, so a run of taps is one change.
struct LimitRows: View {
    let quota: Quota
    var editable = true
    var today: Int? = nil
    var active: Int? = nil
    let save: (Quota) -> Void

    @State private var draft: Quota?
    @State private var pending: Task<Void, Never>?

    var body: some View {
        row(.perDay, "Albums", now: today.map { "\($0) today" })
            .flatListRow()
        row(.atOnce, "Downloading", now: active.flatMap { $0 > 0 ? "\($0) now" : nil })
            .flatListRow()
    }

    private func row(_ kind: Quota.Kind, _ title: String, now: String?) -> some View {
        let shown = draft ?? quota
        let value = shown[kind]
        // At accessibility sizes the name sits above its controls, so neither is squeezed.
        return AdaptiveRow(alignment: .center, spacing: Spacing.xs) {
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                if let now {
                    Text(now).font(.plex(.footnote)).monospacedDigit().foregroundStyle(.inkSecondary)
                }
            }
            Spacer(minLength: Spacing.xs)
            HStack(spacing: Spacing.xs) {
                if editable, value != nil {
                    Button("No limit") { change(kind, to: nil) }
                        .font(.plex(.detail))
                        .foregroundStyle(.ink)
                        .buttonStyle(.glass)
                        .controlSize(.small)
                }
                Text(Quota.label(value, kind))
                    .font(.plex(.bodyMedium))
                    .monospacedDigit()
                    .foregroundStyle(value == nil ? Color.inkSecondary : .ink)
                    .contentTransition(.numericText())
                    .frame(minWidth: 78, alignment: .trailing)
                if editable {
                    HStack(spacing: 0) {
                        Button { change(kind, to: Quota.step(value, kind, by: -1)) } label: {
                            Image(systemName: "minus").hitTarget()
                        }
                        .disabled(value == nil || value == 1)
                        .accessibilityLabel("Fewer")
                        Button { change(kind, to: Quota.step(value, kind, by: 1)) } label: {
                            Image(systemName: "plus").hitTarget()
                        }
                        .disabled(value == Quota.most)
                        .accessibilityLabel("More")
                    }
                    .buttonStyle(.borderless)
                    .font(.glyph(.detail, weight: .semibold))
                    .foregroundStyle(.ink)
                    .glassEffect(.regular.interactive(), in: .capsule)
                }
            }
        }
        .padding(.vertical, Spacing.s)
    }

    private func change(_ kind: Quota.Kind, to value: Int?) {
        var next = draft ?? quota
        next[kind] = value
        withAnimation(.snappy) { draft = next }
        pending?.cancel()
        pending = Task {
            try? await Task.sleep(for: .milliseconds(500))
            guard !Task.isCancelled else { return }
            save(next)
            draft = nil
        }
    }
}
