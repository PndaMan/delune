import SwiftUI

/// Navidrome sign-in, for servers paired by address rather than a one-time code.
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
                VStack(alignment: .leading, spacing: 14) {
                    Text("Sign in")
                        .font(.largeTitle.bold())
                    Text(server.host() ?? server.absoluteString)
                        .font(.headline)
                        .foregroundStyle(.secondary)
                        .padding(.bottom, 12)

                    TextField("Navidrome username", text: $username)
                        .textContentType(.username)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.next)
                        .focused($field, equals: .username)
                        .onSubmit { field = .password }
                        .modifier(InputStyle())
                    SecureField("Password", text: $password)
                        .textContentType(.password)
                        .submitLabel(.go)
                        .focused($field, equals: .password)
                        .onSubmit(signIn)
                        .modifier(InputStyle())

                    Toggle("Stay signed in", isOn: $remember)
                        .padding(.vertical, 4)

                    if let problem {
                        Text(problem)
                            .font(.subheadline)
                            .foregroundStyle(.red)
                    }

                    Button(action: signIn) {
                        Group {
                            if working { ProgressView() } else { Text("Sign in") }
                        }
                        .font(.headline)
                        .frame(maxWidth: .infinity)
                        .frame(height: 50)
                    }
                    .buttonStyle(.borderedProminent)
                    .buttonBorderShape(.roundedRectangle(radius: 14))
                    .disabled(working || username.isEmpty || password.isEmpty)
                }
                .padding(.horizontal, 20)
                .padding(.top, 8)
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Other server") { Task { await app.disconnect() } }
                }
            }
        }
        .onAppear { field = username.isEmpty ? .username : .password }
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
                problem = APIError.from(error).localizedDescription
            }
        }
    }
}

struct InputStyle: ViewModifier {
    func body(content: Content) -> some View {
        content
            .padding(.horizontal, 14)
            .frame(height: 50)
            .background(.quaternary, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }
}
