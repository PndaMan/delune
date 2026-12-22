import SwiftUI

/// Settings → Server: delune's, Navidrome's and the iPhone app's addresses (what invites send) and
/// how long the trash keeps files. `settings` changes them; `people` alone only sees them. An address
/// set by `DELUNE_PUBLIC_URL` is shown, not edited. Each field saves when you leave it, the trash
/// with every step; a tick says it landed, a line with Try again says it didn't.
struct ServerAddressRows: View {
    let access: PeopleRules.ServerAccess
    @Environment(AppModel.self) private var app
    @State private var saved: ServerAddresses?
    @State private var draft = Draft()
    @State private var error: String?
    /// The load failed (nothing to show), as opposed to a change that didn't save.
    @State private var loadError: String?
    @State private var saving: String?
    @State private var savedAt: [String: Date] = [:]
    @State private var last: (update: ServerAddressesUpdate, key: String)?
    @State private var generation = 0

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
                            CommitTextField(field.placeholder, value: saved[keyPath: field.saved] ?? "") { typed in
                                var update = ServerAddressesUpdate()
                                update[keyPath: Self.updateKey(field.title)] = typed
                                commit(update, key: field.title)
                            }
                            .keyboardType(.URL)
                            .textContentType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .multilineTextAlignment(.trailing)
                            .font(.plex(.detail))
                            .foregroundStyle(.inkSecondary)
                            SavedTick(at: savedAt[field.title], saving: saving == field.title)
                        }
                        .padding(.vertical, Spacing.s)
                        .flatListRow()
                    } else {
                        HStack(alignment: .firstTextBaseline) {
                            Text(field.title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                            if locked {
                                Image(systemName: "lock.fill")
                                    .font(.glyph(.caption))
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
                        .padding(.vertical, Spacing.s)
                        .flatListRow()
                    }
                }
                trash(saved)
            } else if let loadError {
                SaveErrorRow(message: loadError) { Task { await load() } }.flatListRow()
            } else {
                SkeletonRows(count: 3, art: .none, inset: false).flatListRow()
            }
            if let error {
                SaveErrorRow(message: error, retry: retry).flatListRow()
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
                SavedTick(at: savedAt["trash"], saving: saving == "trash")
                HStack(spacing: 0) {
                    Button { stepTrash(by: -1) } label: {
                        Image(systemName: "minus").hitTarget()
                    }
                    .disabled(draft.trashDays <= 1)
                    .accessibilityLabel("Fewer days")
                    Button { stepTrash(by: 1) } label: {
                        Image(systemName: "plus").hitTarget()
                    }
                    .disabled(draft.trashDays >= 365)
                    .accessibilityLabel("More days")
                }
                .buttonStyle(.borderless)
                .font(.glyph(.detail, weight: .semibold))
                .foregroundStyle(.ink)
                .glassEffect(.regular.interactive(), in: .capsule)
            }
        }
        .padding(.vertical, Spacing.s)
        .flatListRow()
    }

    private static func updateKey(_ title: String) -> WritableKeyPath<ServerAddressesUpdate, String?> {
        switch title {
        case "delune": \.publicUrl
        case "Navidrome": \.navidromeUrl
        default: \.iosAppUrl
        }
    }

    /// Sends the change that failed again.
    private var retry: (() -> Void)? {
        guard let last else { return nil }
        return { commit(last.update, key: last.key) }
    }

    private func stepTrash(by step: Int) {
        let days = min(365, max(1, draft.trashDays + step))
        withAnimation(.snappy) { draft.trashDays = days }
        commit(ServerAddressesUpdate(trashDays: days), key: "trash")
    }

    private func load() async {
        do {
            let fresh = try await app.api { try await $0.serverAddresses() }
            draft = Draft(fresh)
            saved = fresh
            PeopleCache.shared.addresses = fresh
            loadError = nil
        } catch {
            if saved == nil { loadError = APIError.message(error) }
        }
    }

    /// One change, sent now. The latest answer wins, so quick steps on the trash can't land out of order.
    private func commit(_ update: ServerAddressesUpdate, key: String) {
        generation += 1
        let mine = generation
        saving = key
        error = nil
        last = (update, key)
        Task {
            do {
                let fresh = try await app.api { try await $0.setServerAddresses(update) }
                guard mine == generation else { return }
                saved = fresh
                draft = Draft(fresh)
                PeopleCache.shared.addresses = fresh
                savedAt[key] = .now
                saving = nil
            } catch {
                guard mine == generation else { return }
                saving = nil
                Haptics.error()
                if let saved { draft = Draft(saved) }
                self.error = APIError.message(error)
            }
        }
    }
}
