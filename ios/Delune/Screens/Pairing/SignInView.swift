import SwiftUI

/// Navidrome sign-in, for servers paired by address rather than a one-time code. The moon, the
/// wordmark and two fields on the night sky, like the web's sign-in.
struct SignInView: View {
    let server: URL

    @Environment(AppModel.self) private var app
    @State private var username = Store.username ?? ""
    @State private var password = ""
    @State private var remember = false
    @State private var working = false
    @State private var problem: String?
    @FocusState private var field: Field?

    enum Field { case username, password }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 0) {
                    MoonView.tonight(size: 112, glow: true, minimum: 0.3)
                        .padding(.top, Spacing.xl)
                        .padding(.bottom, Spacing.l)
                    Text("delune")
                        .plexStyle(.display)
                        .foregroundStyle(.ink)
                    Text(server.host() ?? server.absoluteString)
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkTertiary)
                        .padding(.top, Spacing.hair)
                        .padding(.bottom, app.signInNotice == nil ? Spacing.xl : Spacing.l)
                    // Signed out by the server, not by a bug (Mail and Apple Music say why they ask again).
                    if let notice = app.signInNotice {
                        Label(notice, systemImage: "clock.arrow.circlepath")
                            .font(.plex(.bodyMedium))
                            .foregroundStyle(.ink)
                            .padding(.bottom, Spacing.l)
                    }

                    VStack(alignment: .leading, spacing: Spacing.xs) {
                        label("Username")
                        TextField("", text: $username)
                            .textContentType(.username)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .submitLabel(.next)
                            .focused($field, equals: .username)
                            .onSubmit { field = .password }
                            .deluneField(focused: field == .username)
                        label("Password").padding(.top, Spacing.m)
                        SecureField("", text: $password)
                            .textContentType(.password)
                            .submitLabel(.go)
                            .focused($field, equals: .password)
                            .onSubmit(signIn)
                            .deluneField(focused: field == .password)

                        Toggle(isOn: $remember) {
                            Text("Stay signed in").font(.plex(.rowTitle, weight: .regular)).foregroundStyle(.ink)
                        }
                        .tint(.brand)
                        .padding(.vertical, Spacing.xs)

                        if let problem {
                            Label(problem, systemImage: "exclamationmark.circle")
                                .font(.plex(.detail))
                                .foregroundStyle(.danger)
                                .transition(.opacity)
                        }

                        Button(action: signIn) {
                            Group {
                                if working { InlineSpinner(tint: .onBrand) } else { Text("Sign in") }
                            }
                            // As on the web: the button's words at body size, semibold.
                            .font(.plex(.body, weight: .semibold))
                            .frame(maxWidth: .infinity)
                            .frame(height: 50)
                        }
                        .buttonStyle(.glassProminent)
                        .tint(.brand)
                        .foregroundStyle(.onBrand)
                        .disabled(working || username.isEmpty || password.isEmpty)
                        .padding(.top, Spacing.xs)
                        .sensoryFeedback(.success, trigger: app.me != nil) { _, signedIn in signedIn }
                    }

                    Text("Checked by Navidrome, never stored")
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkTertiary)
                        .multilineTextAlignment(.center)
                        .padding(.top, Spacing.xl)
                }
                .padding(.horizontal, Spacing.page)
                .padding(.bottom, Spacing.end)
                .frame(maxWidth: 480)
                .frame(maxWidth: .infinity)
                .animation(.smooth, value: problem)
            }
            .scrollDismissesKeyboard(.interactively)
            .nightSky()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Other server") { Task { await app.disconnect() } }
                }
            }
        }
        .onAppear {
            guard !DemoMode.isOn else { return }
            field = username.isEmpty ? .username : .password
        }
    }

    private func label(_ text: String) -> some View {
        Text(text).font(.plex(.detail)).foregroundStyle(.inkSecondary)
    }

    private func signIn() {
        guard !working, !username.isEmpty, !password.isEmpty else { return }
        working = true
        problem = nil
        Task {
            defer { working = false }
            do {
                try await app.signIn(username: username.trimmingCharacters(in: .whitespaces), password: password, remember: remember)
            } catch {
                Haptics.error()
                problem = APIError.message(error)
            }
        }
    }
}
