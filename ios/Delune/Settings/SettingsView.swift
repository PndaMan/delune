import SwiftUI
import UIKit

/// Flat and short: who you are, where the server is, notifications, and the way out.
struct SettingsView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var push = PushManager.shared
    @State private var confirmingDisconnect = false
    /// nil until the server says, and stays nil on servers without digests.
    @State private var weeklyDigest: Bool? = nil

    private var version: String {
        let short = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
        let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? ""
        return "\(short) (\(build))"
    }

    var body: some View {
        NavigationStack {
            List {
                if let me = app.me {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(me.mode == .open ? "delune" : me.username)
                            .font(.title.bold())
                        if let host = Store.server?.host() {
                            Text(host)
                                .font(.headline)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .padding(.vertical, 8)
                    .listRowSeparator(.hidden, edges: .top)
                }

                Toggle("Notifications", isOn: Binding(
                    get: { push.enabled },
                    set: { on in Task { await push.setEnabled(on) } }
                ))
                .padding(.vertical, 4)

                if let weekly = weeklyDigest {
                    Toggle("Weekly digest", isOn: Binding(
                        get: { weekly },
                        set: { on in
                            weeklyDigest = on
                            Task { try? await app.api { try await $0.setWeeklyDigest(on) } }
                        }
                    ))
                    .padding(.vertical, 4)
                }

                if app.me?.mode == .navidrome, app.canHunt {
                    Toggle("Auto-create playlists", isOn: Binding(
                        get: { app.autoPlaylists },
                        set: { on in Task { await app.setAutoPlaylists(on) } }
                    ))
                    .padding(.vertical, 4)
                }

                if push.enabled, push.authorization == .denied {
                    Button("Allow in Settings") {
                        if let url = URL(string: UIApplication.openSettingsURLString) {
                            UIApplication.shared.open(url)
                        }
                    }
                }

                if app.me?.mode != .open, !Store.pairedWithCode {
                    Button("Sign out") {
                        Task {
                            dismiss()
                            await app.signOut()
                        }
                    }
                    .padding(.vertical, 4)
                }

                Button("Disconnect from this server", role: .destructive) {
                    confirmingDisconnect = true
                }
                .padding(.vertical, 4)

                HStack {
                    Text("Version")
                    Spacer()
                    Text(version).foregroundStyle(.secondary)
                }
                .font(.footnote)
                .listRowSeparator(.hidden, edges: .bottom)
            }
            .listStyle(.plain)
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
            .confirmationDialog("Disconnect?", isPresented: $confirmingDisconnect, titleVisibility: .visible) {
                Button("Disconnect", role: .destructive) {
                    Task {
                        dismiss()
                        await app.disconnect()
                    }
                }
            }
        }
        .task {
            await push.refreshAuthorization()
            weeklyDigest = try? await app.api { try await $0.weeklyDigest() }
        }
    }
}
