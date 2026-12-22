import Observation
import SwiftUI

/// The Soulseek tab's navigation, so links and demo screenshots can push into it.
@MainActor
@Observable
final class SoulseekNavigation {
    static let shared = SoulseekNavigation()
    var path = NavigationPath()
}

/// The Soulseek tab: its own stack with Soulseek at the root.
struct SoulseekTab: View {
    @State private var navigation = SoulseekNavigation.shared

    var body: some View {
        NavigationStack(path: $navigation.path) {
            SoulseekScreen()
        }
    }
}

/// The sharing settings the top of the tab and the Blocked list both read, kept whole so a change
/// to one field sends every other field back untouched. Only people who manage settings load it;
/// the server refuses everyone else.
@MainActor
@Observable
final class SharingLive {
    static let shared = SharingLive()

    private(set) var document: SharingDocument?
    var error: String?
    private(set) var saving = false

    var enabled: Bool { document?.settings["enabled"]?.bool ?? false }
    var slots: Int { document?.settings["slots"]?.int ?? 4 }
    var blocked: [String] {
        (document?.settings["banned"]?.array ?? []).compactMap(\.string)
            .sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
    }

    func load(_ app: AppModel) async {
        guard app.canSettings else { document = nil; return }
        do {
            document = try await app.api { try await $0.sharing() }
            error = nil
        } catch {
            self.error = APIError.message(error)
        }
    }

    /// Shows the change at once and puts it back if the server says no.
    func save(_ app: AppModel, _ change: [String: JSONValue]) async {
        guard var merged = document?.settings else { return }
        let before = document
        merged.merge(change) { _, new in new }
        let settings = merged
        document?.settings = settings
        saving = true
        defer { saving = false }
        do {
            document = try await app.api { try await $0.saveSharing(settings) }
            error = nil
        } catch {
            Haptics.error()
            document = before
            self.error = APIError.message(error)
        }
    }

    func unblock(_ app: AppModel, _ username: String) async {
        let kept = blocked.filter { $0.caseInsensitiveCompare(username) != .orderedSame }
        await save(app, ["banned": .array(kept.map { .string($0) })])
    }
}

private extension JSONValue {
    var array: [JSONValue]? { if case .array(let a) = self { a } else { nil } }
}

/// The top of the Soulseek tab, for people who manage settings: sharing on or off, and how many
/// people can download at once. Both apply as soon as they change.
struct SharingControls: View {
    @Environment(AppModel.self) private var app
    @State private var live = SharingLive.shared
    /// Slots while the stepper moves; saved once it settles.
    @State private var slots: Int?

    var body: some View {
        VStack(spacing: 0) {
            if app.canSettings, let document = live.document {
                Toggle(isOn: Binding(
                    get: { live.enabled },
                    set: { on in Task { await live.save(app, ["enabled": .bool(on)]) } }
                )) {
                    Text("Sharing").font(.plex(.rowTitle)).foregroundStyle(.ink)
                }
                .tint(.brand)
                .disabled(document.libraryDir == nil)
                .padding(.vertical, Spacing.xs)
                .sensoryFeedback(.selection, trigger: live.enabled)

                Divider().overlay(Color.hairline)

                Stepper(value: Binding(get: { slots ?? live.slots }, set: { slots = $0 }), in: 1...20) {
                    HStack {
                        Text("Upload slots").font(.plex(.rowTitle)).foregroundStyle(.ink)
                        Spacer()
                        Text("\(slots ?? live.slots)")
                            .font(.plex(.rowTitle, weight: .regular))
                            .monospacedDigit()
                            .foregroundStyle(.inkSecondary)
                            .contentTransition(.numericText())
                    }
                }
                .padding(.vertical, Spacing.xs)
                .disabled(!live.enabled)

                if let error = live.error {
                    Text(error)
                        .font(.plex(.footnote))
                        .foregroundStyle(.danger)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .task { await live.load(app) }
        .onTopic(["sharing"]) { await live.load(app) }
        .task(id: slots) {
            guard let wanted = slots, wanted != live.slots else { return }
            try? await Task.sleep(for: .milliseconds(600))
            guard !Task.isCancelled else { return }
            await live.save(app, ["slots": .int(Int64(wanted))])
            slots = nil
        }
    }
}

/// People blocked from downloading from us, in People, with a button to let each back in.
struct BlockedRows: View {
    @Environment(AppModel.self) private var app
    @State private var live = SharingLive.shared

    var body: some View {
        if app.canSettings, !live.blocked.isEmpty {
            Section {
                ForEach(live.blocked, id: \.self) { name in
                    FlatRow(name) {
                        PeerAvatar(username: name, size: 40)
                    } trailing: {
                        Button("Unblock") { Task { await live.unblock(app, name) } }
                            .font(.plex(.detail, weight: .semibold))
                            .buttonStyle(.glass)
                            .controlSize(.small)
                    }
                    .flatListRow()
                }
            } header: {
                SectionHeader("Blocked", inList: true).listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
            }
        }
    }
}

#Preview {
    SoulseekTab()
        .environment(AppModel.shared)
        .environment(Router.shared)
}
