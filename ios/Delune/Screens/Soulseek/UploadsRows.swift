import Charts
import SwiftUI

/// The Uploads part: the seed ratio, a month of traffic, who's downloading from us right now, who
/// takes the most, what they take, and what went lately.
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
            EmptyState("You're not sharing anything yet", illumination: 0.1, actionTitle: "Set up sharing") {
                SettingsNavigation.shared.path.append(SettingsRoute.sharing)
            }
            .listRowSeparator(.hidden)
            .flatListRow()
        } else if let history = model.history {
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

            sendingNow
            takers(history)
            wanted(history)
            recent(history)
        } else if let error = model.error {
            ErrorState(error) { Task { await model.loadAll() } }
                .listRowSeparator(.hidden)
                .flatListRow()
        } else {
            LoadingState().listRowSeparator(.hidden).flatListRow()
        }
    }

    // MARK: Sending now

    @ViewBuilder
    private var sendingNow: some View {
        let sending = model.sending
        let queued = model.queued
        Section {
            if sending.isEmpty {
                Text("No uploads")
                    .font(.plex(.body))
                    .foregroundStyle(.inkSecondary)
                    .padding(.vertical, Spacing.xs)
                    .listRowSeparator(.hidden)
                    .flatListRow()
            }
            ForEach(sending) { upload in liveRow(upload) }
            if !queued.isEmpty {
                Button {
                    withAnimation(.smooth) { showQueue.toggle() }
                } label: {
                    HStack {
                        let people = Set(queued.map(\.username)).count
                        Text("\(Format.plural(queued.count, "file")) waiting, for \(Format.plural(people, "person", "people"))")
                        Spacer()
                        Image(systemName: "chevron.down")
                            .font(.system(size: 12, weight: .semibold))
                            .rotationEffect(.degrees(showQueue ? 180 : 0))
                    }
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .padding(.vertical, 12)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .flatListRow()
                if showQueue {
                    ForEach(queued.prefix(200)) { upload in liveRow(upload) }
                }
            }
        } header: {
            CountedHeader(title: "Sending now", count: sending.count)
                .listRowInsets(EdgeInsets(top: 0, leading: Spacing.page, bottom: 0, trailing: Spacing.page))
        }
    }

    private func liveRow(_ upload: SoulseekUpload) -> some View {
        let album = SoulseekPath.album(ofFile: upload.filename)
        let progress = upload.size > 0 ? Double(upload.bytes) / Double(upload.size) : 0
        return HStack(spacing: Spacing.s) {
            CoverArt.folder(
                artist: album?.artist, album: album?.album ?? "", context: SoulseekPath.context(upload.filename),
                size: CoverSize.small, progress: upload.status == .transferring ? progress : nil)
            VStack(alignment: .leading, spacing: 3) {
                Text(SoulseekPath.trackTitle(upload.filename))
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text([upload.username, album?.album].compactMap { $0 }.joined(separator: ", "))
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                Text(detail(upload))
                    .font(.plex(.footnote))
                    .monospacedDigit()
                    .foregroundStyle(.inkTertiary)
                    .lineLimit(1)
                    .contentTransition(.numericText())
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, 8)
        .contentShape(Rectangle())
        .flatListRow()
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            Button(role: .destructive) { Task { await model.cancel(upload) } } label: {
                Label("Cancel", systemImage: "xmark")
            }
            Button { model.blocking = upload.username } label: {
                Label("Block", systemImage: "nosign")
            }
            .tint(.orange)
        }
        .contextMenu {
            Button { soulseek.open(.user(upload.username)) } label: {
                Label("\(upload.username)'s shares", systemImage: "folder")
            }
            Button(role: .destructive) { Task { await model.cancel(upload) } } label: {
                Label("Cancel", systemImage: "xmark")
            }
            Button(role: .destructive) { model.blocking = upload.username } label: {
                Label("Block \(upload.username)", systemImage: "nosign")
            }
        }
    }

    private func detail(_ upload: SoulseekUpload) -> String {
        switch upload.status {
        case .transferring:
            let speed = Format.speed(upload.speed)
            let amount = "\(Format.bytes(upload.bytes)) of \(Format.bytes(upload.size))"
            return speed.isEmpty ? amount : "\(amount), \(speed)"
        case .connecting: return "Connecting"
        default: return Format.bytes(upload.size)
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
                            PeerAvatar(username: person.username, size: 40)
                        } trailing: {
                            Text(Format.bytes(person.bytes))
                                .font(.plex(.detail))
                                .monospacedDigit()
                                .foregroundStyle(.ink)
                        }
                    }
                    .buttonStyle(.plain)
                    .flatListRow()
                    .swipeActions(edge: .trailing) {
                        Button { model.blocking = person.username } label: {
                            Label("Block", systemImage: "nosign")
                        }
                        .tint(.orange)
                    }
                }
            } header: {
                SectionHeader("Who downloads from you")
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
                        VStack(alignment: .trailing, spacing: 3) {
                            Text(Format.plural(album.people, "person", "people"))
                                .font(.plex(.detail))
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
                SectionHeader("Most wanted from you")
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
                        .foregroundStyle(.brand)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Spacing.s)
                        .listRowSeparator(.hidden)
                        .flatListRow()
                }
            } header: {
                SectionHeader("Recently")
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
                .font(.system(size: 22))
                .foregroundStyle(sent ? Color.qualityLossless : Color.inkTertiary)
                .frame(width: 28)
            VStack(alignment: .leading, spacing: 2) {
                Text(SoulseekPath.trackTitle(record.filename))
                    .font(.plex(.body))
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
        .padding(.vertical, 8)
        .contentShape(Rectangle())
        .onTapGesture { soulseek.open(.user(record.username)) }
        .flatListRow()
    }
}

/// The seed ratio as the page's big number, what it means, the period in two figures, and a
/// chart of each day: what went out above the line, what came in below.
private struct Balance: View {
    var history: TransferHistory
    var period: HistoryPeriod
    var sharing: SharingSummary?

    @Environment(AppModel.self) private var app

    @State private var picked: Date?

    private var ratio: SeedRatio { SeedRatio(up: history.uploadedBytes, down: history.downloadedBytes) }
    private var days: [TransferDay] { TransferDays.days(history.hours, count: period.days) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(ratio.text)
                .font(.plex(size: 64, weight: .bold, relativeTo: .largeTitle))
                .tracking(-1.6)
                .monospacedDigit()
                .foregroundStyle(ratioColor)
                .contentTransition(.numericText())
                .padding(.top, Spacing.l)
            Text(ratio.verdict)
                .font(.plex(.body))
                .foregroundStyle(.inkSecondary)
                .padding(.top, 2)

            HStack(spacing: Spacing.l) {
                figure(Format.bytes(history.uploadedBytes), "sent", systemImage: "arrow.up", tint: .brand)
                figure(Format.bytes(history.downloadedBytes), "received", systemImage: "arrow.down", tint: .inkSecondary)
            }
            .padding(.top, Spacing.l)

            Text(footnote)
                .font(.plex(.footnote))
                .foregroundStyle(.inkSecondary)
                .padding(.top, Spacing.xs)

            // A gentle nudge when we take more than we give: sharing more is the fix.
            if ratio.standing == .taking, app.canSettings {
                Button("Share more") { SettingsNavigation.shared.path.append(SettingsRoute.sharing) }
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glass)
                    .controlSize(.small)
                    .padding(.top, Spacing.s)
            }

            chart.padding(.top, Spacing.xl)
        }
        .padding(.bottom, Spacing.xs)
        .animation(.smooth, value: history)
    }

    private var ratioColor: Color {
        switch ratio.standing {
        case .generous: .qualityLossless
        case .taking: .qualityHiRes
        default: .ink
        }
    }

    private var footnote: String {
        let files = history.filesSent == 1 ? "1 file" : "\(history.filesSent.formatted()) files"
        let people = history.people == 1 ? "1 person" : "\(history.people.formatted()) people"
        var text = "\(files) to \(people)"
        if period != .all {
            text += ", \(Format.bytes(history.allTimeUploadedBytes)) sent all time"
        }
        if sharing?.settings.enabled == false { text = "Sharing is off. " + text }
        return text
    }

    private func figure(_ value: String, _ label: String, systemImage: String, tint: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Image(systemName: systemImage)
                .font(.system(size: 14, weight: .bold))
                .foregroundStyle(tint)
            Text(value)
                .font(.plex(.headline))
                .monospacedDigit()
                .foregroundStyle(.ink)
            Text(label)
                .font(.plex(.detail))
                .foregroundStyle(.inkSecondary)
        }
        .accessibilityElement(children: .combine)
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
                    Text("↑ \(Format.bytes(day.up))").foregroundStyle(.brand)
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
                    .foregroundStyle(barColor(day, Color.brand))
                    .cornerRadius(2)
                BarMark(x: .value("Day", day.date, unit: .day), y: .value("Received", -Double(day.down) * 0.65))
                    .foregroundStyle(barColor(day, Color.ink.opacity(0.28)))
                    .cornerRadius(2)
                RuleMark(y: .value("Zero", 0))
                    .foregroundStyle(Color.hairline)
                    .lineStyle(StrokeStyle(lineWidth: 1))
            }
            .chartXAxis(.hidden)
            .chartYAxis(.hidden)
            .chartLegend(.hidden)
            .chartXSelection(value: $picked)
            .frame(height: 168)
            .sensoryFeedback(.selection, trigger: pickedDay?.date)
            .accessibilityLabel("Traffic per day")

            HStack {
                Text(days.first?.date.formatted(.dateTime.day().month(.abbreviated)) ?? "")
                Spacer()
                Text("Today")
            }
            .font(.plex(.caption))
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
