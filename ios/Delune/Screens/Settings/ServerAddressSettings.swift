import SwiftUI

/// Settings → Server: delune's, Navidrome's and the iPhone app's addresses (what invites send) and
/// how long the trash keeps files. `settings` changes them; `people` alone only sees them. An address
/// set by `DELUNE_PUBLIC_URL` is shown, not edited.
struct ServerAddressRows: View {
    let access: PeopleRules.ServerAccess
    @Environment(AppModel.self) private var app
    @State private var saved: ServerAddresses?
    @State private var draft = Draft()
    @State private var error: String?
    @State private var saving = false

    struct Draft: Equatable {
        var publicUrl = ""
        var navidromeUrl = ""
        var iosAppUrl = ""
        var trashDays = 30

        init() {}
        init(_ s: ServerAddresses) {
            publicUrl = s.publicUrl ?? ""
            navidromeUrl = s.navidromeUrl ?? ""
            iosAppUrl = s.iosAppUrl ?? ""
            trashDays = s.trashDays
        }
    }

    struct Field: Identifiable {
        var key: WritableKeyPath<Draft, String>
        var saved: KeyPath<ServerAddresses, String?>
        var title: String
        var placeholder: String
        var id: String { title }
    }

    private static var fields: [Field] {
        [
            Field(key: \.publicUrl, saved: \.publicUrl, title: "delune", placeholder: "https://delune.example.com"),
            Field(key: \.navidromeUrl, saved: \.navidromeUrl, title: "Navidrome", placeholder: "https://music.example.com"),
            Field(key: \.iosAppUrl, saved: \.iosAppUrl, title: "iPhone app", placeholder: "https://testflight.apple.com/join/…"),
        ]
    }

    var body: some View {
        Section {
            if let saved {
                ForEach(Self.fields) { field in
                    let locked = field.title == "delune" && saved.publicUrlLocked
                    if access == .edit, !locked {
                        HStack(spacing: Spacing.m) {
                            Text(field.title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                            TextField(field.placeholder, text: $draft[dynamicMember: field.key])
                                .keyboardType(.URL)
                                .textContentType(.URL)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .multilineTextAlignment(.trailing)
                                .font(.plex(.detail))
                                .foregroundStyle(.inkSecondary)
                                .disabled(saving)
                        }
                        .padding(.vertical, 12)
                        .flatListRow()
                    } else {
                        HStack(alignment: .firstTextBaseline) {
                            Text(field.title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                            if locked {
                                Image(systemName: "lock.fill")
                                    .font(.system(size: 12))
                                    .foregroundStyle(.inkTertiary)
                                    .accessibilityLabel("Set on the server")
                            }
                            Spacer(minLength: Spacing.m)
                            Text(saved[keyPath: field.saved] ?? "Not set")
                                .font(.plex(.detail))
                                .foregroundStyle(.inkSecondary)
                                .lineLimit(1)
                                .truncationMode(.middle)
                                .textSelection(.enabled)
                        }
                        .padding(.vertical, 12)
                        .flatListRow()
                    }
                }
                trash(saved)
                if access == .edit, draft != Draft(saved) {
                    Button { save(saved) } label: {
                        HStack(spacing: Spacing.xs) {
                            if saving { ProgressView().controlSize(.small) }
                            Text("Save")
                        }
                        .font(.plex(.bodyMedium))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 4)
                    }
                    .buttonStyle(.glassProminent)
                    .tint(.brand)
                    .disabled(saving)
                    .padding(.vertical, Spacing.xs)
                    .flatListRow()
                }
            } else if error == nil {
                ProgressView().frame(maxWidth: .infinity).padding().flatListRow()
            }
            if let error {
                Text(error).font(.plex(.footnote)).foregroundStyle(.danger).flatListRow()
            }
        } header: {
            SettingsHeader("Addresses")
        }
        .task {
            // The last copy straight away (invites keep one), then the server's.
            if saved == nil, let cached = PeopleCache.shared.addresses {
                saved = cached
                draft = Draft(cached)
            }
            await load()
        }
    }

    private func trash(_ saved: ServerAddresses) -> some View {
        HStack(spacing: Spacing.xs) {
            Text("Trash").font(.plex(.rowTitle)).foregroundStyle(.ink)
            Spacer(minLength: Spacing.m)
            let days = access == .edit ? draft.trashDays : saved.trashDays
            Text(Format.plural(days, "day"))
                .font(.plex(access == .edit ? .bodyMedium : .detail))
                .monospacedDigit()
                .foregroundStyle(access == .edit ? Color.ink : .inkSecondary)
                .contentTransition(.numericText())
            if access == .edit {
                HStack(spacing: 0) {
                    Button { withAnimation(.snappy) { draft.trashDays = max(1, draft.trashDays - 1) } } label: {
                        Image(systemName: "minus").frame(width: 34, height: 30)
                    }
                    .disabled(draft.trashDays <= 1)
                    .accessibilityLabel("Fewer days")
                    Button { withAnimation(.snappy) { draft.trashDays = min(365, draft.trashDays + 1) } } label: {
                        Image(systemName: "plus").frame(width: 34, height: 30)
                    }
                    .disabled(draft.trashDays >= 365)
                    .accessibilityLabel("More days")
                }
                .buttonStyle(.borderless)
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(.ink)
                .glassEffect(.regular.interactive(), in: .capsule)
                .disabled(saving)
            }
        }
        .padding(.vertical, 10)
        .flatListRow()
    }

    private func load() async {
        do {
            let fresh = try await app.api { try await $0.serverAddresses() }
            // Keep anything typed while the fresh copy was on its way.
            let typing = saved.map { draft != Draft($0) } ?? false
            if !typing { draft = Draft(fresh) }
            saved = fresh
            PeopleCache.shared.addresses = fresh
            error = nil
        } catch {
            self.error = APIError.message(error)
        }
    }

    private func save(_ saved: ServerAddresses) {
        func changed(_ mine: String, _ theirs: String?) -> String? {
            let trimmed = mine.trimmingCharacters(in: .whitespaces)
            return trimmed == (theirs ?? "") ? nil : trimmed
        }
        let update = ServerAddressesUpdate(
            publicUrl: saved.publicUrlLocked ? nil : changed(draft.publicUrl, saved.publicUrl),
            navidromeUrl: changed(draft.navidromeUrl, saved.navidromeUrl),
            iosAppUrl: changed(draft.iosAppUrl, saved.iosAppUrl),
            trashDays: draft.trashDays == saved.trashDays ? nil : draft.trashDays)
        saving = true
        error = nil
        Task {
            defer { saving = false }
            do {
                let fresh = try await app.api { try await $0.setServerAddresses(update) }
                self.saved = fresh
                draft = Draft(fresh)
                PeopleCache.shared.addresses = fresh
                Haptics.success()
            } catch {
                Haptics.error()
                self.error = APIError.message(error)
            }
        }
    }
}
