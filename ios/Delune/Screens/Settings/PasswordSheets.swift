import SwiftUI
import UIKit
import UniformTypeIdentifiers

// Invite (Navidrome admins) and Reset password. A password lives only in these sheets' state: it is
// never logged, saved or cached, and goes when the sheet closes.

/// Three words to start with, fresh ones on demand, or one typed in.
private struct PasswordChoice {
    var words = PasswordChoice.make()
    var typed: String?

    var password: String { typed ?? words }
    var valid: Bool { password.count >= Passwords.minimum }

    static func make() -> String {
        if DemoMode.isOn { return "harbor-velvet-comet" }
        return Passwords.threeWords() ?? ""
    }
}

private struct PasswordPicker: View {
    @Binding var choice: PasswordChoice
    var disabled: Bool
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: Spacing.xs) {
            if choice.typed != nil {
                TextField("Password", text: Binding(get: { choice.typed ?? "" }, set: { choice.typed = $0 }))
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .privacySensitive()
                    .focused($focused)
                    .font(.mono(.headline, weight: .medium))
                    .foregroundStyle(.ink)
                    .onAppear { focused = true }
                Spacer(minLength: 0)
                circle("textformat.abc", "Use words") { choice.typed = nil }
            } else {
                Text(choice.words)
                    .font(.mono(.headline, weight: .medium))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .privacySensitive()
                    .contentTransition(.opacity)
                Spacer(minLength: 0)
                circle("arrow.clockwise", "New words") {
                    withAnimation(.snappy) { choice.words = PasswordChoice.make() }
                }
                circle("keyboard", "Type one") { choice.typed = "" }
            }
        }
        .padding(.vertical, Spacing.xs)
        .disabled(disabled)
    }

    private func circle(_ systemImage: String, _ label: String, _ action: @escaping () -> Void) -> some View {
        Button {
            Haptics.impact()
            action()
        } label: {
            Image(systemName: systemImage)
        }
        .buttonStyle(.glass)
        .buttonBorderShape(.circle)
        .accessibilityLabel(label)
    }
}

/// The server's addresses for the share text, and where delune is open now when none is set.
@MainActor
private enum Handoff {
    static var fallback: String {
        DemoMode.isOn ? "https://music.example.com" : (Store.server?.absoluteString ?? "")
    }

    /// Copies for this phone only, and only for a couple of minutes.
    static func copy(_ text: String) {
        UIPasteboard.general.setItems(
            [[UTType.plainText.identifier: text]],
            options: [.localOnly: true, .expirationDate: Date().addingTimeInterval(120)]
        )
        Haptics.success()
    }
}

/// A big initial on a tint from the name, with a tick once they're in.
private struct NewFace: View {
    var name: String
    var done = false

    var body: some View {
        ZStack {
            Circle().fill(.wash)
            Text(name.first.map { String($0).uppercased() } ?? "?")
                .font(.plex(.display, weight: .semibold))
                .foregroundStyle(.inkSecondary)
                .contentTransition(.opacity)
        }
        .frame(width: 92, height: 92)
        .overlay(alignment: .bottomTrailing) {
            if done {
                Image(systemName: "checkmark.circle.fill")
                    .font(.glyph(.title))
                    .symbolRenderingMode(.palette)
                    .foregroundStyle(Color.white, Color.statusGood)
                    .background(Circle().fill(.ground))
                    .transition(.scale.combined(with: .opacity))
            }
        }
        .accessibilityHidden(true)
    }
}

// MARK: - Invite

struct InviteSheet: View {
    @Environment(AppModel.self) private var app
    @State private var cache = PeopleCache.shared
    @State private var name = ""
    @State private var username = ""
    /// Once they type a username themselves, the name stops filling it in.
    @State private var usernameEdited = false
    @State private var choice = PasswordChoice()
    @State private var working = false
    @State private var problem: String?
    @State private var done: (name: String, username: String, password: String)?
    /// The password has been copied or shared: only then may a swipe close the sheet.
    @State private var handedOver = false
    @Environment(\.dismiss) private var dismiss

    private var ready: Bool {
        !username.trimmingCharacters(in: .whitespaces).isEmpty && choice.valid && !working
    }

    var body: some View {
        // Closes at the top left like every sheet; the one filled action is Invite, then Share.
        // Once they're in, the password exists only here: Done ends it (HIG), and nothing closes
        // it by accident before it's been copied or shared.
        NavigationStack {
            ScrollView {
                if let done {
                    result(done)
                } else {
                    form
                }
            }
            .nightSky()
            .modifier(InviteBar(finished: done != nil, done: { dismiss() }))
        }
        .interactiveDismissDisabled(done != nil && !handedOver)
        .task {
            await cache.loadAddresses(app)
            if DemoMode.screen == .inviteDone, done == nil {
                name = "Nan"
                username = "nan"
                await invite()
            } else if DemoMode.screen == .invite, name.isEmpty {
                name = "Nan"
                username = "nan"
            }
        }
    }

    private var form: some View {
        VStack(spacing: Spacing.m) {
            NewFace(name: name)
                .padding(.top, Spacing.s)
            TextField("Name", text: $name)
                .font(.plex(.title))
                .multilineTextAlignment(.center)
                .foregroundStyle(.ink)
                .textInputAutocapitalization(.words)
                .autocorrectionDisabled()
                .submitLabel(.next)
                .onChange(of: name) { _, next in
                    if !usernameEdited { username = Usernames.suggest(from: next) }
                }
            TextField("Username", text: Binding(get: { username }, set: { username = $0; usernameEdited = true }))
                .font(.plex(.body))
                .multilineTextAlignment(.center)
                .foregroundStyle(.inkSecondary)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .textContentType(.username)
                .padding(.top, -Spacing.xs)

            PasswordPicker(choice: $choice, disabled: working)
                .padding(.top, Spacing.l)

            if let problem {
                Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).frame(maxWidth: .infinity, alignment: .leading)
            }

            StickyActionButton(title: "Invite", isEnabled: ready, isWorking: working) {
                Task { await invite() }
            }
            .padding(.top, Spacing.s)
        }
        .padding(.horizontal, Spacing.page)
    }

    private func result(_ done: (name: String, username: String, password: String)) -> some View {
        let first = done.name.split(whereSeparator: \.isWhitespace).first.map(String.init) ?? done.username.firstName
        let message = ShareMessage.invite(
            name: first, username: done.username, password: done.password, addresses: cache.addresses,
            fallback: Handoff.fallback)
        return VStack(spacing: Spacing.m) {
            NewFace(name: first, done: true)
                .padding(.top, Spacing.s)
            Text("\(first)'s in")
                .plexStyle(.title)
                .foregroundStyle(.ink)
            Text(message)
                .font(.plex(.body))
                .foregroundStyle(.ink)
                .textSelection(.enabled)
                .privacySensitive()
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(Spacing.m)
                .background(Color.white.opacity(0.06), in: .rect(cornerRadius: 20))
            HStack(spacing: Spacing.xs) {
                Button {
                    Handoff.copy(message)
                    handedOver = true
                } label: {
                    Label("Copy", systemImage: "doc.on.doc").frame(maxWidth: .infinity).padding(.vertical, Spacing.xs)
                }
                .buttonStyle(.glass)
                ShareLink(item: message) {
                    Label("Share", systemImage: "square.and.arrow.up").frame(maxWidth: .infinity).padding(.vertical, Spacing.xs)
                }
                .buttonStyle(.glassProminent)
                .tint(.brand)
                .simultaneousGesture(TapGesture().onEnded { handedOver = true })
            }
            .font(.plex(.headline))
            .controlSize(.large)
        }
        .padding(.horizontal, Spacing.page)
    }

    private func invite() async {
        let made = Invite(
            username: username.trimmingCharacters(in: .whitespaces),
            name: name.trimmingCharacters(in: .whitespaces).isEmpty ? nil : name.trimmingCharacters(in: .whitespaces),
            password: choice.password)
        working = true
        problem = nil
        defer { working = false }
        do {
            cache.people = try await app.api { try await $0.invite(made) }
            Haptics.success()
            withAnimation(.smooth) { done = (made.name ?? made.username, made.username, made.password) }
        } catch {
            Haptics.error()
            problem = APIError.message(error)
        }
    }
}

/// The invite's bar: the close x while filling it in; once they're in, Done at the top right
/// instead, since the password can't be seen again after.
private struct InviteBar: ViewModifier {
    var finished: Bool
    var done: () -> Void

    @ViewBuilder
    func body(content: Content) -> some View {
        if finished {
            content
                .detailPage("Invite")
                .navigationBarBackButtonHidden()
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Done", role: .confirm, action: done)
                    }
                }
        } else {
            content.sheetBar("Invite")
        }
    }
}

// MARK: - Reset password

struct ResetPasswordSheet: View {
    let person: Person
    @Environment(AppModel.self) private var app
    @State private var cache = PeopleCache.shared
    @State private var choice = PasswordChoice()
    @State private var working = false
    @State private var problem: String?
    @State private var done: NewPassword?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Spacing.m) {
                    SheetTitle("New password for \(person.firstName)")

                    if let done {
                        let message = ShareMessage.reset(
                            name: person.firstName, username: done.username, password: done.password,
                            addresses: cache.addresses, fallback: Handoff.fallback)
                        Text(done.password)
                            .font(.mono(.section, weight: .semibold))
                            .foregroundStyle(.ink)
                            .textSelection(.enabled)
                            .privacySensitive()
                            .lineLimit(2)
                            .minimumScaleFactor(0.6)
                            .padding(.vertical, Spacing.l)
                            .frame(maxWidth: .infinity)
                        HStack(spacing: Spacing.xs) {
                            Button { Handoff.copy(done.password) } label: {
                                Label("Copy", systemImage: "doc.on.doc").frame(maxWidth: .infinity).padding(.vertical, Spacing.xs)
                            }
                            .buttonStyle(.glass)
                            ShareLink(item: message) {
                                Label("Share", systemImage: "square.and.arrow.up").frame(maxWidth: .infinity).padding(.vertical, Spacing.xs)
                            }
                            .buttonStyle(.glassProminent)
                            .tint(.brand)
                        }
                        .font(.plex(.headline))
                        .controlSize(.large)
                    } else {
                        PasswordPicker(choice: $choice, disabled: working)
                        if let problem {
                            Text(problem).font(.plex(.footnote)).foregroundStyle(.danger)
                        }
                        StickyActionButton(title: "Set password", isEnabled: choice.valid && !working, isWorking: working) {
                            Task { await reset() }
                        }
                        .padding(.top, Spacing.s)
                    }
                }
                .padding(.horizontal, Spacing.page)
            }
            .nightSky()
            .sheetBar("New password for \(person.firstName)")
        }
        .task {
            await cache.loadAddresses(app)
            if DemoMode.screen == .resetPassword, done == nil { await reset() }
        }
    }

    private func reset() async {
        let (username, password) = (person.username, choice.password)
        working = true
        problem = nil
        defer { working = false }
        do {
            let made = try await app.api { try await $0.resetPassword(username, password: password) }
            Haptics.success()
            withAnimation(.smooth) { done = made }
        } catch {
            Haptics.error()
            problem = APIError.message(error)
        }
    }
}
