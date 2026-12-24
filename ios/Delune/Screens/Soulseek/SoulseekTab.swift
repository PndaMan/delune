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

/// The sharing settings the top of the tab, Settings › Sharing and the Blocked list all read, kept
/// whole so a change to one field sends every other field back untouched. Only people who manage
/// settings load it; the server refuses everyone else.
@MainActor
@Observable
final class SharingLive {
    static let shared = SharingLive()

    /// The two settings both screens show with the same controls (`SharingSwitchRows`).
    static let keys = ["enabled", "slots"]
    static let slotRange = 1...20

    private(set) var document: SharingDocument?
    /// Why the settings didn't load, or why the last change didn't save.
    private(set) var failure: APIError?
    private(set) var saving = false

    var error: String? { failure?.localizedDescription }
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
            failure = nil
        } catch {
            let failed = APIError.from(error)
            if !failed.isCancelled { failure = failed }
        }
    }

    /// What another screen saved, so the next change here doesn't send it back stale.
    func adopt(_ saved: SharingDocument) {
        document = saved
        failure = nil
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
            failure = nil
        } catch {
            Haptics.error()
            document = before
            failure = APIError.from(error)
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
    @Environment(Router.self) private var router

    var body: some View {
        if app.canSettings {
            VStack(spacing: 0) {
                SharingSwitchRows(inList: false) { router.go(.settingsSection(.connections)) }
            }
            .loadsSharing()
        }
    }
}

/// Sharing on or off and the upload slots, the same on the tab and in Settings › Sharing, from
/// one `SharingLive`. With no music folder there's nothing to share: the way to choose one
/// stands where the switch would be. A failed load says why instead of vanishing. The page around
/// it loads them (`loadsSharing`): until then there are no rows here to start a load.
struct SharingSwitchRows: View {
    /// Each part its own list row (Settings); otherwise stacked with a hairline (the tab).
    var inList = true
    /// Opens where the music folder is chosen.
    var chooseFolder: () -> Void
    @Environment(AppModel.self) private var app
    @State private var live = SharingLive.shared
    /// Slots while the stepper moves; saved once it settles.
    @State private var slots: Int?

    var body: some View {
        Group {
            if let document = live.document {
                if document.libraryDir == nil {
                    Button(action: chooseFolder) {
                        SettingsLabel(title: "Choose a music folder", systemImage: "folder.badge.plus", tint: .brand)
                    }
                    .buttonStyle(.plain)
                    .modifier(SharingRow(inList: inList))
                } else {
                    sharingSwitch.modifier(SharingRow(inList: inList))
                    if !inList { Divider().overlay(Color.hairline) }
                    slotStepper.modifier(SharingRow(inList: inList))
                }
                if let error = live.error {
                    Text(error)
                        .font(.plex(.footnote))
                        .foregroundStyle(.danger)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .modifier(SharingRow(inList: inList))
                }
            } else if let failure = live.failure {
                ReasonLine(error: failure) { Task { await live.load(app) } }
                    .padding(.vertical, Spacing.xs)
                    .modifier(SharingRow(inList: inList))
            }
        }
    }

    private var sharingSwitch: some View {
        Toggle(isOn: Binding(
            get: { live.enabled },
            set: { on in Task { await live.save(app, ["enabled": .bool(on)]) } }
        )) {
            Text("Sharing").font(.plex(.rowTitle)).foregroundStyle(.ink)
        }
        .tint(.brand)
        .padding(.vertical, Spacing.xs)
        .sensoryFeedback(.selection, trigger: live.enabled)
    }

    private var slotStepper: some View {
        Stepper(value: Binding(get: { slots ?? live.slots }, set: { slots = $0 }), in: SharingLive.slotRange) {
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
        .task(id: slots) {
            guard let wanted = slots, wanted != live.slots else { return }
            // Waits for the stepper to settle, so one save goes for several taps.
            try? await Task.sleep(for: .milliseconds(600))
            guard !Task.isCancelled else { return }
            await live.save(app, ["slots": .int(Int64(wanted))])
            slots = nil
        }
    }
}

extension View {
    /// Loads `SharingLive`, and again when sharing changes. On something that's always there: a list
    /// never runs `.task` for a group with no rows.
    func loadsSharing() -> some View { modifier(LoadsSharing()) }
}

private struct LoadsSharing: ViewModifier {
    @Environment(AppModel.self) private var app

    func body(content: Content) -> some View {
        content
            .task { await SharingLive.shared.load(app) }
            .onTopic(["sharing"]) { await SharingLive.shared.load(app) }
    }
}

/// In a List each part is its own flat row; on the tab they sit in one VStack.
private struct SharingRow: ViewModifier {
    var inList: Bool

    @ViewBuilder
    func body(content: Content) -> some View {
        if inList { content.flatListRow() } else { content }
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
                        PeerAvatar(username: name, size: AvatarSize.row)
                    } trailing: {
                        Button("Unblock") { Task { await live.unblock(app, name) } }
                            .rowButton()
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
