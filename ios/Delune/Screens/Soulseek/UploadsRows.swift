import Charts
import SwiftUI

/// The Uploads part: who's downloading from us right now (only when someone is), what went out and
/// came in with a month of traffic, who takes the most, what they take, and what went lately.
struct UploadsRows: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @Environment(SoulseekModel.self) private var soulseek
    @State private var showQueue = false
    @State private var recentShown = 15

    private var model: UploadsModel { soulseek.uploads }

    var body: some View {
        @Bindable var model = model
        if model.notSharing {
            // Sharing is a server setting: only people who may change it get the way in.
            EmptyState("You're not sharing anything yet", illumination: 0.1,
                       actionTitle: app.canSettings ? "Set up sharing" : nil) {
                router.go(.settingsSection(.sharing))
            }
            .listRowSeparator(.hidden)
            .flatListRow()
        } else if let history = model.history {
            sendingNow

            Picker("Period", selection: $model.period) {
                ForEach(HistoryPeriod.allCases) { Text($0.label).tag($0) }
            }
            .pickerStyle(.segmented)
            .padding(.top, Spacing.xs)
            .listRowSeparator(.hidden)
            .flatListRow()

            Balance(history: history, period: model.period, sharing: model.sharing)
                .listRowSeparator(.hidden)
                .flatListRow()

            takers(history)
            wanted(history)
            recent(history)
        } else if let error = model.error {
            ErrorState(error) { Task { await model.loadAll() } }
                .listRowSeparator(.hidden)
                .flatListRow()
        } else {
            LoadingState(inList: true).listRowSeparator(.hidden).flatListRow()
        }
    }

    // MARK: Sending now

    @ViewBuilder
    private var sendingNow: some View {
        let sending = model.sending
        let queued = model.queued
        if !sending.isEmpty || !queued.isEmpty || model.hasFinished {
            Section {
                ForEach(sending) { upload in liveRow(upload) }
                if !queued.isEmpty {
                    Button {
                        withAnimation(.smooth) { showQueue.toggle() }
                    } label: {
                        HStack(spacing: Spacing.s) {
                            let people = Set(queued.map(\.username)).count
                            Image(systemName: "hourglass")
                                .font(.glyph(.rowTitle, weight: .medium))
                                .frame(width: CoverSize.small)
                            Text("\(queued.count.formatted()) waiting")
                                .font(.plex(.rowTitle))
                                .foregroundStyle(.ink)
                            Spacer()
                            Text(Format.plural(people, "person", "people"))
                                .font(.plex(.footnote))
                                .monospacedDigit()
                            Image(systemName: "chevron.down")
                                .font(.glyph(.caption, weight: .semibold))
                                .rotationEffect(.degrees(showQueue ? 180 : 0))
                        }
                        .foregroundStyle(.inkSecondary)
                        .padding(.vertical, Spacing.s)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                    if showQueue {
                        ForEach(queued.prefix(200)) { upload in liveRow(upload) }
                    }
                }
            } header: {
                HStack(alignment: .center) {
                    CountedHeader(title: "Sending now", count: sending.count)
                    Spacer(minLength: Spacing.xs)
                    if model.hasFinished {
                        Button("Clear finished") { Task { await model.clearFinished() } }
                            .font(.plex(.bodyMedium))
                            .buttonStyle(.glass)
                            .controlSize(.small)
                    }
                }
                .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
            }
        }
    }

    private func liveRow(_ upload: SoulseekUpload) -> some View {
        let album = SoulseekPath.album(ofFile: upload.filename)
        let progress = upload.size > 0 ? Double(upload.bytes) / Double(upload.size) : 0
        return HStack(spacing: Spacing.s) {
            CoverArt.folder(
                artist: album?.artist, album: album?.album ?? "", context: SoulseekPath.context(upload.filename),
                size: CoverSize.small, progress: upload.status == .transferring ? progress : nil)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(SoulseekPath.trackTitle(upload.filename))
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text(upload.username)
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            liveTrailing(upload)
        }
        .padding(.vertical, Spacing.xs)
        .contentShape(Rectangle())
        .flatListRow()
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            Button(role: .destructive) { Task { await model.cancel(upload) } } label: {
                Label("Cancel", systemImage: "xmark")
            }
            // Blocking edits the sharing settings, which the server keeps to settings holders.
            if app.canSettings {
                Button { model.block(upload.username) } label: {
                    Label("Block", systemImage: "hand.raised")
                }
                .tint(.statusWait)
            }
        }
        .contextMenu {
            Button { soulseek.open(.user(upload.username)) } label: {
                Label("\(upload.username)'s shares", systemImage: "folder")
            }
            Divider()
            Button(role: .destructive) { Task { await model.cancel(upload) } } label: {
                Label("Cancel", systemImage: "xmark")
            }
            if app.canSettings {
                Button(role: .destructive) { model.block(upload.username) } label: {
                    Label("Block \(upload.username)", systemImage: "hand.raised")
                }
            }
        }
    }

    /// Speed while it moves, a glyph while it connects or waits, the size otherwise.
    @ViewBuilder
    private func liveTrailing(_ upload: SoulseekUpload) -> some View {
        switch upload.status {
        case .transferring:
            Text(Format.speed(upload.speed).isEmpty ? Format.bytes(upload.bytes) : Format.speed(upload.speed))
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.ink)
                .contentTransition(.numericText())
        case .connecting:
            Image(systemName: "antenna.radiowaves.left.and.right")
                .font(.glyph(.body))
                .foregroundStyle(.inkTertiary)
                .symbolEffect(.variableColor.iterative, isActive: true)
                .accessibilityLabel("Connecting")
        default:
            Text(Format.bytes(upload.size))
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
        }
    }

    // MARK: Who and what

    @ViewBuilder
    private func takers(_ history: TransferHistory) -> some View {
        if !history.topPeople.isEmpty {
            Section {
                ForEach(history.topPeople.prefix(8)) { person in
                    Button { soulseek.open(.user(person.username)) } label: {
                        FlatRow(person.username, detail: "\(Format.plural(person.files, "file")), \(Format.ago(person.lastAt))") {
                            PeerAvatar(username: person.username, size: AvatarSize.row)
                        } trailing: {
                            Text(Format.bytes(person.bytes))
                                .font(.plex(.footnote))
                                .monospacedDigit()
                                .foregroundStyle(.ink)
                        }
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                    .swipeActions(edge: .trailing) {
                        if app.canSettings {
                            Button { model.block(person.username) } label: {
                                Label("Block", systemImage: "hand.raised")
                            }
                            .tint(.statusWait)
                        }
                    }
                }
            } header: {
                SectionHeader("Top people", inList: true)
                    .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
            }
        }
    }

    @ViewBuilder
    private func wanted(_ history: TransferHistory) -> some View {
        if !history.topAlbums.isEmpty {
            Section {
                ForEach(history.topAlbums.prefix(8)) { album in
                    let name = Format.albumName(album.title)
                    FlatRow(name, detail: album.parent.map(SoulseekPath.displayName) ?? "Unknown artist") {
                        CoverArt.folder(
                            artist: album.parent, album: name, context: SoulseekPath.context(album.folder), size: CoverSize.small)
                    } trailing: {
                        VStack(alignment: .trailing, spacing: Spacing.hair) {
                            Text(Format.plural(album.people, "person", "people"))
                                .font(.plex(.footnote))
                                .foregroundStyle(.ink)
                            Text(Format.bytes(album.bytes))
                                .font(.plex(.footnote))
                                .foregroundStyle(.inkSecondary)
                        }
                        .monospacedDigit()
                    }
                    .flatListRow()
                }
            } header: {
                SectionHeader("Top albums", inList: true)
                    .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
            }
        }
    }

    @ViewBuilder
    private func recent(_ history: TransferHistory) -> some View {
        if !history.recent.isEmpty {
            Section {
                ForEach(Array(history.recent.prefix(recentShown).enumerated()), id: \.offset) { _, record in
                    recentRow(record)
                }
                if history.recent.count > recentShown {
                    Button("Show more") { withAnimation { recentShown += 30 } }
                        .font(.plex(.bodyMedium))
                        .foregroundStyle(.inkSecondary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Spacing.s)
                        .listRowSeparator(.hidden)
                        .flatListRow()
                }
            } header: {
                SectionHeader("Recently", inList: true)
                    .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
            }
        }
    }

    private func recentRow(_ record: UploadRecord) -> some View {
        let sent = record.status == .completed
        let album = SoulseekPath.album(ofFile: record.filename)
        var detail = [record.username, album?.album].compactMap { $0 }
        if !sent { detail.append(record.reason ?? (record.status == .cancelled ? "stopped" : "failed")) }
        return HStack(spacing: Spacing.s) {
            Image(systemName: sent ? "checkmark.circle.fill" : "xmark.circle")
                .font(.glyph(.section))
                .foregroundStyle(sent ? Color.qualityLossless : Color.inkTertiary)
                .frame(width: 28)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(SoulseekPath.trackTitle(record.filename))
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text(detail.joined(separator: ", "))
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            Text(Format.ago(record.finishedAt))
                .font(.plex(.footnote))
                .monospacedDigit()
                .foregroundStyle(.inkTertiary)
        }
        .padding(.vertical, Spacing.xs)
        .contentShape(Rectangle())
        .onTapGesture { soulseek.open(.user(record.username)) }
        .flatListRow()
    }
}

/// Sent and received for the period in two big figures, and a
/// chart of each day: what went out above the line, what came in below.
private struct Balance: View {
    var history: TransferHistory
    var period: HistoryPeriod
    var sharing: SharingSummary?

    @Environment(AppModel.self) private var app

    @State private var picked: Date?

    private var days: [TransferDay] { TransferDays.days(history.hours, count: period.days) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline, spacing: Spacing.xl) {
                figure(Format.bytes(history.uploadedBytes), "Sent", systemImage: "arrow.up", tint: .ink)
                figure(Format.bytes(history.downloadedBytes), "Received", systemImage: "arrow.down", tint: .inkSecondary)
            }
            .padding(.top, Spacing.l)

            chart.padding(.top, Spacing.xl)
        }
        .padding(.bottom, Spacing.xs)
        .animation(.smooth, value: history)
    }

    private func figure(_ value: String, _ label: String, systemImage: String, tint: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
            Image(systemName: systemImage)
                .font(.glyph(.detail, weight: .bold))
                .foregroundStyle(tint)
            Text(value)
                .font(.plex(.title, weight: .bold))
                .tracking(-0.6)
                .monospacedDigit()
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .foregroundStyle(.ink)
                .contentTransition(.numericText())
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(label) \(value)")
    }

    private var pickedDay: TransferDay? {
        guard let picked else { return nil }
        return days.first { Calendar.current.isDate($0.date, inSameDayAs: picked) }
    }

    private var chart: some View {
        VStack(alignment: .leading, spacing: Spacing.s) {
            HStack {
                if let day = pickedDay {
                    Text(day.date.formatted(.dateTime.day().month(.abbreviated)))
                        .foregroundStyle(.ink)
                    Spacer()
                    Text("↑ \(Format.bytes(day.up))").foregroundStyle(.ink)
                    Text("↓ \(Format.bytes(day.down))").foregroundStyle(.inkSecondary).padding(.leading, Spacing.s)
                } else {
                    // Keeps the line's height for when a day is picked; the picker names the period.
                    Text(" ").accessibilityHidden(true)
                    Spacer()
                }
            }
            .font(.plex(.footnote))
            .monospacedDigit()

            Chart(days) { day in
                BarMark(x: .value("Day", day.date, unit: .day), y: .value("Sent", Double(day.up)))
                    .foregroundStyle(barColor(day, Color.ink))
                    .cornerRadius(2)
                BarMark(x: .value("Day", day.date, unit: .day), y: .value("Received", -Double(day.down) * 0.65))
                    .foregroundStyle(barColor(day, Color.inkTertiary))
                    .cornerRadius(2)
                RuleMark(y: .value("Zero", 0))
                    .foregroundStyle(Color.hairline)
                    .lineStyle(StrokeStyle(lineWidth: 1))
            }
            .chartXAxis(.hidden)
            .chartYAxis(.hidden)
            .chartLegend(.hidden)
            .chartXSelection(value: $picked)
            .frame(height: 132)
            .sensoryFeedback(.selection, trigger: pickedDay?.date)
            .accessibilityLabel("Traffic per day")

            HStack {
                Text(days.first?.date.formatted(.dateTime.day().month(.abbreviated)) ?? "")
                Spacer()
                Text("Today")
            }
            .font(.plex(.footnote))
            .foregroundStyle(.inkTertiary)
        }
    }

    private func barColor(_ day: TransferDay, _ color: Color) -> Color {
        guard let pickedDay else { return color }
        return pickedDay.date == day.date ? color : color.opacity(0.35)
    }
}

private extension String {
    var capitalizedFirst: String { prefix(1).uppercased() + dropFirst() }
}
