import SwiftUI

// Settings the iPhone used to send to the web: the speed schedule, the Soulseek profile and
// blocked people, and the artists everyone follows.

// MARK: - Speed schedule

extension SharingDraft {
    /// The schedule in the draft, if one is set.
    var schedule: [String: JSONValue]? {
        if case .object(let object) = draft["schedule"] { object } else { nil }
    }

    /// On: slower uploads in the evening (the web's starting point), in this phone's time zone.
    func setSchedule(_ on: Bool) {
        draft["schedule"] = on
            ? .object(SpeedSchedule.evening(timeZone: TimeZone.current.identifier))
            : .null
    }

    func scheduleTime(_ key: String) -> Binding<Date> {
        Binding(
            get: { SpeedSchedule.date(minute: self.schedule?[key]?.int ?? 0, in: self.scheduleZone) },
            set: { self.setScheduleValue(key, .int(Int64(SpeedSchedule.minute(of: $0, in: self.scheduleZone)))) }
        )
    }

    func scheduleLimit(_ key: String) -> Binding<Int?> {
        Binding(
            get: { self.schedule?[key]?.int },
            set: { self.setScheduleValue(key, $0.map { .int(Int64($0)) } ?? .null) }
        )
    }

    var scheduleZone: TimeZone {
        schedule?["time_zone"]?.string.flatMap(TimeZone.init(identifier:)) ?? .current
    }

    private func setScheduleValue(_ key: String, _ value: JSONValue) {
        guard var object = schedule else { return }
        object[key] = value
        draft["schedule"] = .object(object)
    }
}

enum SpeedSchedule {
    static func evening(timeZone: String) -> [String: JSONValue] {
        [
            "start_minute": .int(18 * 60), "end_minute": .int(23 * 60),
            "upload_limit_kib": .int(256), "download_limit_kib": .null,
            "time_zone": .string(timeZone),
        ]
    }

    /// Minutes after midnight as a time today, in `zone`.
    static func date(minute: Int, in zone: TimeZone, now: Date = Date()) -> Date {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        let midnight = calendar.startOfDay(for: now)
        return calendar.date(byAdding: .minute, value: minute, to: midnight) ?? midnight
    }

    /// A time's minutes after midnight, in `zone`.
    static func minute(of date: Date, in zone: TimeZone) -> Int {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        let parts = calendar.dateComponents([.hour, .minute], from: date)
        return (parts.hour ?? 0) * 60 + (parts.minute ?? 0)
    }
}

/// Slower (or faster) transfers for part of each day, under Downloads' limits.
struct ScheduleSection: View {
    var model: SharingDraft

    var body: some View {
        Section {
            SettingsToggle(title: "Schedule", isOn: Binding(get: { model.schedule != nil }, set: { model.setSchedule($0) }))
                .flatListRow()
            if model.schedule != nil {
                time("From", "start_minute")
                time("Until", "end_minute")
                SettingsNumberField(title: "Upload limit, KiB/s", value: model.scheduleLimit("upload_limit_kib")).flatListRow()
                SettingsNumberField(title: "Download limit, KiB/s", value: model.scheduleLimit("download_limit_kib")).flatListRow()
            }
        } header: {
            SettingsHeader("Evenings")
        }
    }

    private func time(_ title: String, _ key: String) -> some View {
        DatePicker(selection: model.scheduleTime(key), displayedComponents: .hourAndMinute) {
            Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink)
        }
        .environment(\.timeZone, model.scheduleZone)
        .padding(.vertical, Spacing.xs)
        .flatListRow()
    }
}

// MARK: - Profile and blocked people

/// What other Soulseek users read about you, and who can't download from you.
struct SharingProfileSection: View {
    var model: SharingDraft
    @State private var blocking = ""

    private var banned: [String] {
        if case .array(let names) = model.draft["banned"] { names.compactMap(\.string).filter { !$0.isEmpty } } else { [] }
    }

    var body: some View {
        Section {
            TextField("Sharing with delune", text: Binding(
                get: { model.draft["description"]?.string ?? "" },
                set: { model.draft["description"] = $0.isEmpty ? .null : .string(String($0.prefix(1000))) }
            ), axis: .vertical)
            .lineLimit(2...6)
            .font(.plex(.body))
            .foregroundStyle(.ink)
            .padding(.vertical, Spacing.s)
            .flatListRow()
        } header: {
            SettingsHeader("Profile")
        }
        Section {
            ForEach(banned, id: \.self) { name in
                HStack(spacing: Spacing.s) {
                    PeerAvatar(username: name, size: 36)
                    Text(name).font(.plex(.rowTitle)).foregroundStyle(.ink).lineLimit(1)
                    Spacer()
                    Button("Unblock") { setBanned(banned.filter { $0 != name }) }
                        .font(.plex(.bodyMedium))
                        .buttonStyle(.glass)
                        .controlSize(.small)
                }
                .padding(.vertical, Spacing.xs)
                .flatListRow()
            }
            HStack(spacing: Spacing.s) {
                TextField("Soulseek username", text: $blocking)
                    .font(.plex(.body))
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .onSubmit(block)
                Button("Block", action: block)
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glass)
                    .controlSize(.small)
                    .disabled(blocking.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            .padding(.vertical, Spacing.xs)
            .flatListRow()
        } header: {
            SettingsHeader("Blocked people")
        }
    }

    private func block() {
        let name = blocking.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        if !banned.contains(where: { $0.caseInsensitiveCompare(name) == .orderedSame }) { setBanned(banned + [name]) }
        blocking = ""
    }

    private func setBanned(_ names: [String]) {
        withAnimation(.smooth) { model.draft["banned"] = .array(names.map { .string($0) }) }
    }
}

// MARK: - Artists you follow

/// Everyone's followed artists, whose new releases show in Search. Unfollow what you added, or
/// anything if you may delete.
struct FollowsSettings: View {
    @Environment(AppModel.self) private var app
    @State private var follows: [Follow]?
    @State private var error: String?
    @State private var working: Set<Int64> = []

    var body: some View {
        SettingsPage("Artists you follow") {
            SettingsLoad(value: follows, error: error, retry: { Task { await load() } }) { follows in
                if follows.isEmpty {
                    EmptyState("No one followed yet", illumination: 0.15).titleRow()
                }
                ForEach(follows.sorted { $0.artist.localizedCaseInsensitiveCompare($1.artist) == .orderedAscending }, id: \.deezerId) { follow in
                    FlatRow(follow.artist, detail: follow.addedBy.flatMap { $0 == app.me?.username ? nil : $0.firstName }) {
                        CoverArt(follow.picture, size: 44, cornerRadius: 22)
                    } trailing: {
                        if canRemove(follow) {
                            Button { unfollow(follow) } label: {
                                if working.contains(follow.deezerId) { ProgressView().controlSize(.mini) } else { Text("Unfollow") }
                            }
                            .font(.plex(.bodyMedium))
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .disabled(working.contains(follow.deezerId))
                        }
                    }
                    .flatListRow()
                }
            }
        }
        .refreshable { await load() }
        .task { await load() }
        .onTopic(["follows"]) { await load() }
    }

    private func canRemove(_ follow: Follow) -> Bool {
        guard let me = app.me else { return false }
        return me.permissions.delete || follow.addedBy == nil || follow.addedBy == me.username
    }

    private func load() async {
        do {
            let list = try await app.api { try await $0.follows() }
            withAnimation(.smooth) { follows = list }
            error = nil
        } catch {
            self.error = APIError.message(error)
        }
    }

    private func unfollow(_ follow: Follow) {
        working.insert(follow.deezerId)
        Task {
            do {
                try await app.api { try await $0.unfollow(follow) }
                Haptics.success()
                withAnimation(.smooth) { follows?.removeAll { $0.deezerId == follow.deezerId } }
            } catch {
                Haptics.error()
                self.error = APIError.message(error)
            }
            working.remove(follow.deezerId)
        }
    }
}
