import SwiftUI
import UIKit

/// The Settings tab (placeholder for the full settings list, spec D §1): who you are, the server,
/// notifications, and the way out. Flat rows, no cards.
struct SettingsView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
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
                PageTitle("Settings")
                    .flatListRow()
                    .listRowSeparator(.hidden)

                if let me = app.me {
                    FlatRow(
                        me.mode == .open ? "delune" : me.username.capitalized,
                        detail: DemoMode.isOn ? "demo.delune" : Store.server?.host()
                    ) {
                        AvatarView(username: me.username, version: me.avatar, size: 52)
                    } trailing: {
                        Text(me.admin ? "Admin" : "Member")
                            .font(.plex(.footnote))
                            .foregroundStyle(.inkSecondary)
                    }
                    .flatListRow()
                }

                Section {
                    Toggle("Notifications", isOn: Binding(
                        get: { push.enabled },
                        set: { on in Task { await push.setEnabled(on) } }
                    ))
                    .font(.plex(.rowTitle))
                    .padding(.vertical, 6)
                    .flatListRow()

                    if let weekly = weeklyDigest {
                        Toggle("Weekly digest", isOn: Binding(
                            get: { weekly },
                            set: { on in
                                weeklyDigest = on
                                Task { try? await app.api { try await $0.setWeeklyDigest(on) } }
                            }
                        ))
                        .font(.plex(.rowTitle))
                        .padding(.vertical, 6)
                        .flatListRow()
                    }

                    if push.enabled, push.authorization == .denied {
                        Button("Allow in Settings") {
                            if let url = URL(string: UIApplication.openSettingsURLString) {
                                UIApplication.shared.open(url)
                            }
                        }
                        .font(.plex(.rowTitle))
                        .flatListRow()
                    }
                } header: {
                    SectionHeader("Notifications")
                }

                Section {
                    row("History", systemImage: "clock.arrow.circlepath") { router.present(.history) }
                    row("Wishlist", systemImage: "list.star") { router.present(.wishlist) }
                } header: {
                    SectionHeader("Your music")
                }

                Section {
                    if app.me?.mode != .open, !Store.pairedWithCode {
                        row("Sign out", systemImage: "rectangle.portrait.and.arrow.right") {
                            Task { await app.signOut() }
                        }
                    }
                    Button(role: .destructive) { confirmingDisconnect = true } label: {
                        Label("Disconnect from this server", systemImage: "xmark.circle")
                            .font(.plex(.rowTitle))
                            .foregroundStyle(.danger)
                            .padding(.vertical, 6)
                    }
                    .flatListRow()

                    HStack {
                        Text("Version")
                        Spacer()
                        Text(version).monospacedDigit()
                    }
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .padding(.vertical, 6)
                    .flatListRow()
                    .listRowSeparator(.hidden, edges: .bottom)
                } header: {
                    SectionHeader("This phone")
                }
            }
            .listStyle(.plain)
            .listSectionSeparator(.hidden)
            .nightSky()
            .deluneTopBar("Settings")
            .confirmationDialog("Disconnect?", isPresented: $confirmingDisconnect, titleVisibility: .visible) {
                Button("Disconnect", role: .destructive) {
                    Task { await app.disconnect() }
                }
            }
        }
        .task {
            await push.refreshAuthorization()
            weeklyDigest = try? await app.api { try await $0.weeklyDigest() }
        }
    }

    private func row(_ title: String, systemImage: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: systemImage)
                .font(.plex(.rowTitle))
                .foregroundStyle(.ink)
                .padding(.vertical, 6)
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .flatListRow()
    }
}

#Preview {
    SettingsView()
        .environment(AppModel.shared)
        .environment(Router.shared)
}
