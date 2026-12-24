import AppIntents
import SwiftUI
import WidgetKit

// The widgets' faces. They're built into the app too, so the demo's widget gallery (and CI's
// screenshots of it) draw exactly what the Home Screen does. Each takes the snapshot and its images
// and the family it's drawn in; none of them fetches anything.

/// A snapshot and its covers at one moment: what a timeline holds.
struct SnapshotEntry: TimelineEntry {
    var date: Date
    var snapshot: WidgetSnapshot
    /// Cover JPEGs by image key.
    var images: [String: Data] = [:]
    /// False when this build has no App Group, so the app can't hand the widget anything.
    var linked = true

    func image(_ key: String?) -> Data? { key.flatMap { images[$0] } }

    static let preview = SnapshotEntry(date: WidgetSnapshot.preview.updatedAt, snapshot: .preview)
}

// MARK: - Now downloading

/// The download furthest along, its ring and its tracks, and what's waiting to be checked.
struct DownloadsWidgetView: View {
    var entry: SnapshotEntry
    var family: WidgetFamily

    private var snapshot: WidgetSnapshot { entry.snapshot }
    private var brand: Color { WidgetStyle.brand(snapshot.accent) }

    var body: some View {
        Group {
            if !entry.linked {
                WidgetMessage.openApp(family)
            } else if !snapshot.signedIn {
                WidgetMessage(text: "Not signed in", symbol: "moon", family: family)
            } else if let job = snapshot.leadDownload {
                switch family {
                case .accessoryCircular: circular(job)
                case .accessoryRectangular: rectangular(job)
                case .systemMedium: medium(job)
                default: small(job)
                }
            } else if snapshot.readyToCheck > 0 {
                ready
            } else {
                WidgetMessage(text: "Nothing on the way", symbol: "arrow.down", family: family)
            }
        }
        .widgetURL(snapshot.leadDownload == nil && snapshot.readyToCheck > 0 ? DeluneLink.review : DeluneLink.downloads)
    }

    private func tracks(_ job: WidgetDownload) -> String {
        job.filesTotal > 0 ? "\(job.filesDone) of \(job.filesTotal)" : "Queued"
    }

    private func small(_ job: WidgetDownload) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .top) {
                WidgetCover(data: entry.image(job.image), cornerRadius: 12)
                    .frame(width: 70, height: 70)
                Spacer(minLength: 0)
                WidgetRing(progress: job.progress, color: brand, lineWidth: 3.5)
                    .frame(width: 24, height: 24)
                    .widgetAccentable()
            }
            Spacer(minLength: 0)
            Text(job.title)
                .font(WidgetStyle.plex(15, .semibold))
                .foregroundStyle(WidgetStyle.ink)
                .lineLimit(1)
            Text(tracks(job))
                .font(WidgetStyle.plex(13.5))
                .monospacedDigit()
                .foregroundStyle(WidgetStyle.inkSecondary)
        }
    }

    private func medium(_ job: WidgetDownload) -> some View {
        HStack(spacing: 14) {
            WidgetCover(data: entry.image(job.image), cornerRadius: 14)
            VStack(alignment: .leading, spacing: 0) {
                Text(job.title)
                    .font(WidgetStyle.plex(18, .semibold))
                    .foregroundStyle(WidgetStyle.ink)
                    .lineLimit(2)
                if let artist = job.artist {
                    Text(artist)
                        .font(WidgetStyle.plex(15))
                        .foregroundStyle(WidgetStyle.inkSecondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 6)
                HStack(spacing: 8) {
                    WidgetRing(progress: job.progress, color: brand, lineWidth: 3.5)
                        .frame(width: 22, height: 22)
                        .widgetAccentable()
                    Text(tracks(job))
                        .font(WidgetStyle.plex(15, .medium))
                        .monospacedDigit()
                        .foregroundStyle(WidgetStyle.ink)
                    if snapshot.downloads.count > 1 {
                        Spacer(minLength: 4)
                        Text("+\(snapshot.downloads.count - 1)")
                            .font(WidgetStyle.plex(13.5))
                            .monospacedDigit()
                            .foregroundStyle(WidgetStyle.inkSecondary)
                    }
                }
                if snapshot.readyToCheck > 0 {
                    Link(destination: DeluneLink.review) {
                        Label("\(snapshot.readyToCheck) ready to check", systemImage: "checkmark")
                            .font(WidgetStyle.plex(14, .medium))
                            .foregroundStyle(brand)
                            .lineLimit(1)
                            .padding(.top, 10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .overlay(alignment: .top) { WidgetStyle.hairline.frame(height: 1) }
                            .padding(.top, 10)
                    }
                    .widgetAccentable()
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func circular(_ job: WidgetDownload) -> some View {
        Gauge(value: max(0.02, job.progress)) {
            Image(systemName: "arrow.down")
        } currentValueLabel: {
            Image(systemName: "arrow.down")
                .font(.system(size: 16, weight: .semibold))
        }
        .gaugeStyle(.accessoryCircularCapacity)
        .accessibilityLabel("\(job.title), \(Int((job.progress * 100).rounded())) percent")
    }

    private func rectangular(_ job: WidgetDownload) -> some View {
        HStack(spacing: 10) {
            Gauge(value: max(0.02, job.progress)) { EmptyView() }
                .gaugeStyle(.accessoryCircularCapacity)
                .frame(width: 40, height: 40)
            VStack(alignment: .leading, spacing: 1) {
                Text(job.title)
                    .font(WidgetStyle.plex(15, .semibold))
                    .lineLimit(1)
                Text(tracks(job))
                    .font(WidgetStyle.plex(13.5))
                    .monospacedDigit()
                    .opacity(0.8)
            }
            Spacer(minLength: 0)
        }
    }

    private var ready: some View {
        VStack(alignment: family == .systemMedium ? .leading : .center, spacing: 4) {
            if family == .accessoryCircular {
                ZStack {
                    AccessoryWidgetBackground()
                    Text("\(snapshot.readyToCheck)")
                        .font(WidgetStyle.plex(22, .bold))
                }
            } else {
                Image(systemName: "checkmark.circle.fill")
                    .font(.system(size: 26, weight: .semibold))
                    .foregroundStyle(brand)
                    .widgetAccentable()
                Text("\(snapshot.readyToCheck) ready to check")
                    .font(WidgetStyle.plex(family == .accessoryRectangular ? 15 : 16, .semibold))
                    .foregroundStyle(family.isAccessory ? Color.primary : WidgetStyle.ink)
                    .multilineTextAlignment(family == .systemMedium ? .leading : .center)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: family == .systemMedium ? .leading : .center)
    }
}

// MARK: - Explore pick

/// Today's pick, cover to the edges, with a way to get it.
struct PickWidgetView: View {
    var entry: SnapshotEntry

    var body: some View {
        if entry.snapshot.signedIn, let pick = entry.snapshot.pick {
            ZStack(alignment: .bottomLeading) {
                LinearGradient(colors: [.clear, .black.opacity(0.75)], startPoint: .center, endPoint: .bottom)
                    .padding(-20)
                VStack(alignment: .leading, spacing: 1) {
                    Text(pick.title)
                        .font(WidgetStyle.plex(15, .semibold))
                        .lineLimit(2)
                    if let artist = pick.artist {
                        Text(artist)
                            .font(WidgetStyle.plex(13.5))
                            .opacity(0.8)
                            .lineLimit(1)
                    }
                }
                .foregroundStyle(.white)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
            .overlay(alignment: .topTrailing) {
                Link(destination: pick.link ?? DeluneLink.explore) {
                    Image(systemName: "arrow.down")
                        .font(.system(size: 16, weight: .bold))
                        .foregroundStyle(.white)
                        .frame(width: 36, height: 36)
                        .background(.black.opacity(0.35), in: Circle())
                        .overlay(Circle().strokeBorder(.white.opacity(0.18), lineWidth: 1))
                }
                .accessibilityLabel("Get \(pick.title)")
                .padding(-4)
            }
            .widgetURL(pick.link ?? DeluneLink.explore)
        } else {
            Group {
                if entry.linked {
                    WidgetMessage(text: entry.snapshot.signedIn ? "No pick yet" : "Not signed in", symbol: "safari", family: .systemSmall)
                } else {
                    WidgetMessage.openApp(.systemSmall)
                }
            }
            .widgetURL(DeluneLink.explore)
        }
    }

    /// The cover fills the widget, behind the content margins.
    @ViewBuilder
    static func background(_ entry: SnapshotEntry) -> some View {
        if entry.snapshot.signedIn, let pick = entry.snapshot.pick,
           let data = entry.image(pick.image), let image = UIImage(data: data) {
            Image(uiImage: image)
                .resizable()
                .widgetAccentedRenderingMode(.accentedDesaturated)
                .scaledToFill()
        } else {
            WidgetSky()
        }
    }
}

// MARK: - Recently added

/// The newest albums in the library: four covers in a row (medium), or a square of four (small).
struct RecentWidgetView: View {
    var entry: SnapshotEntry
    var family: WidgetFamily

    var body: some View {
        let albums = Array(entry.snapshot.recent.prefix(4))
        if !entry.linked {
            WidgetMessage.openApp(family)
                .widgetURL(DeluneLink.explore)
        } else if !entry.snapshot.signedIn || albums.isEmpty {
            WidgetMessage(text: entry.snapshot.signedIn ? "Nothing added yet" : "Not signed in",
                          symbol: "square.stack", family: family)
                .widgetURL(DeluneLink.explore)
        } else if family == .systemSmall {
            Grid(horizontalSpacing: 8, verticalSpacing: 8) {
                GridRow {
                    cover(albums, 0)
                    cover(albums, 1)
                }
                GridRow {
                    cover(albums, 2)
                    cover(albums, 3)
                }
            }
            .widgetURL(albums.first?.link)
        } else {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text("Recently added")
                        .font(WidgetStyle.plex(16, .semibold))
                        .foregroundStyle(WidgetStyle.ink)
                    Spacer(minLength: 0)
                    WidgetRefreshButton()
                }
                HStack(alignment: .top, spacing: 12) {
                    ForEach(albums) { album in
                        Link(destination: album.link ?? DeluneLink.explore) {
                            VStack(alignment: .leading, spacing: 5) {
                                WidgetCover(data: entry.image(album.image), cornerRadius: 9)
                                Text(album.artist ?? album.title)
                                    .font(WidgetStyle.plex(12.5))
                                    .foregroundStyle(WidgetStyle.inkSecondary)
                                    .lineLimit(1)
                            }
                        }
                    }
                    ForEach(albums.count..<4, id: \.self) { _ in Color.clear.aspectRatio(1, contentMode: .fit) }
                }
            }
            .frame(maxHeight: .infinity, alignment: .top)
        }
    }

    @ViewBuilder
    private func cover(_ albums: [WidgetAlbum], _ index: Int) -> some View {
        if index < albums.count {
            Link(destination: albums[index].link ?? DeluneLink.explore) {
                WidgetCover(data: entry.image(albums[index].image), cornerRadius: 10)
            }
        } else {
            WidgetStyle.washMuted.clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
    }
}

// MARK: - New from an artist you follow

/// The newest release from someone followed: cover to the edges, the artist's photo, the day it
/// came out, and Get (a link: it opens the album in the app, where the session lives).
struct FollowedNewWidgetView: View {
    var entry: SnapshotEntry

    var body: some View {
        if entry.linked, entry.snapshot.signedIn, let album = entry.snapshot.followedNew {
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .top) {
                    WidgetAvatar(data: entry.image(album.artistImage), name: album.artist ?? album.title)
                        .frame(width: 44, height: 44)
                    Spacer(minLength: 4)
                    if let released = album.released {
                        Text(WidgetDay.label(released, now: entry.date))
                            .font(WidgetStyle.plex(13.5, .semibold))
                            .lineLimit(1)
                            .shadow(color: .black.opacity(0.4), radius: 4)
                    }
                }
                Spacer(minLength: 0)
                HStack(alignment: .bottom, spacing: 6) {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(album.artist ?? album.title)
                            .font(WidgetStyle.plex(15, .semibold))
                            .lineLimit(1)
                        if album.artist != nil {
                            Text(album.title)
                                .font(WidgetStyle.plex(13.5))
                                .opacity(0.8)
                                .lineLimit(2)
                        }
                    }
                    Spacer(minLength: 0)
                    Link(destination: album.link ?? DeluneLink.radar) {
                        Image(systemName: "arrow.down")
                            .font(.system(size: 15, weight: .bold))
                            .frame(width: 34, height: 34)
                            .background(.black.opacity(0.35), in: Circle())
                            .overlay(Circle().strokeBorder(.white.opacity(0.18), lineWidth: 1))
                    }
                    .accessibilityLabel("Get \(album.title)")
                    .padding(.trailing, -4)
                    .padding(.bottom, -4)
                }
            }
            .foregroundStyle(.white)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            .widgetURL(DeluneLink.radar)
        } else {
            Group {
                if entry.linked {
                    WidgetMessage(text: entry.snapshot.signedIn ? "Nothing new" : "Not signed in",
                                  symbol: "person.crop.circle", family: .systemSmall)
                } else {
                    WidgetMessage.openApp(.systemSmall)
                }
            }
            .widgetURL(DeluneLink.radar)
        }
    }

    /// The cover fills the widget, darkened at the top and bottom for the words.
    @ViewBuilder
    static func background(_ entry: SnapshotEntry) -> some View {
        if entry.linked, entry.snapshot.signedIn, let album = entry.snapshot.followedNew,
           let data = entry.image(album.image), let image = UIImage(data: data) {
            ZStack {
                Image(uiImage: image)
                    .resizable()
                    .widgetAccentedRenderingMode(.accentedDesaturated)
                    .scaledToFill()
                LinearGradient(stops: [.init(color: .black.opacity(0.45), location: 0), .init(color: .clear, location: 0.35),
                                       .init(color: .clear, location: 0.5), .init(color: .black.opacity(0.75), location: 1)],
                               startPoint: .top, endPoint: .bottom)
            }
        } else if entry.linked, entry.snapshot.signedIn, entry.snapshot.followedNew != nil {
            LinearGradient(colors: [WidgetStyle.brand(entry.snapshot.accent).opacity(0.85), Color(white: 0.08)],
                           startPoint: .topLeading, endPoint: .bottomTrailing)
        } else {
            WidgetSky()
        }
    }
}

// MARK: - Out this week

/// Followed artists' releases from the last seven days: four covers in a row.
struct OutThisWeekWidgetView: View {
    var entry: SnapshotEntry

    var body: some View {
        let albums = Array(entry.snapshot.outThisWeek(asOf: entry.date).prefix(4))
        if !entry.linked {
            WidgetMessage.openApp(.systemMedium)
                .widgetURL(DeluneLink.radar)
        } else if !entry.snapshot.signedIn {
            WidgetMessage(text: "Not signed in", symbol: "calendar", family: .systemMedium)
                .widgetURL(DeluneLink.radar)
        } else {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text("Out this week")
                        .font(WidgetStyle.plex(16, .semibold))
                        .foregroundStyle(WidgetStyle.ink)
                    Spacer(minLength: 0)
                    WidgetRefreshButton()
                }
                if albums.isEmpty {
                    Text("Nothing yet")
                        .font(WidgetStyle.plex(14, .medium))
                        .foregroundStyle(WidgetStyle.inkSecondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    HStack(alignment: .top, spacing: 12) {
                        ForEach(albums) { album in
                            Link(destination: album.link ?? DeluneLink.radar) {
                                VStack(alignment: .leading, spacing: 5) {
                                    WidgetCover(data: entry.image(album.image), cornerRadius: 9)
                                    Text(album.artist ?? album.title)
                                        .font(WidgetStyle.plex(12.5))
                                        .foregroundStyle(WidgetStyle.inkSecondary)
                                        .lineLimit(1)
                                }
                            }
                            .accessibilityLabel([album.title, album.artist].compactMap { $0 }.joined(separator: ", "))
                        }
                        ForEach(albums.count..<4, id: \.self) { _ in Color.clear.aspectRatio(1, contentMode: .fit) }
                    }
                }
            }
            .frame(maxHeight: .infinity, alignment: .top)
            .widgetURL(DeluneLink.radar)
        }
    }
}

// MARK: - Upgrades

/// On the Lock Screen: how many library albums a better copy could replace.
struct UpgradesAccessoryView: View {
    var entry: SnapshotEntry

    private var count: Int? { entry.linked && entry.snapshot.signedIn ? entry.snapshot.upgrades : nil }

    var body: some View {
        ZStack {
            AccessoryWidgetBackground()
            VStack(spacing: 0) {
                Image(systemName: "arrow.up.circle")
                    .font(.system(size: count == nil ? 24 : 15, weight: .semibold))
                if let count {
                    Text(count > 999 ? "999+" : "\(count)")
                        .font(WidgetStyle.plex(count > 99 ? 15 : 18, .bold))
                        .monospacedDigit()
                        .minimumScaleFactor(0.6)
                        .lineLimit(1)
                }
            }
            .widgetAccentable()
        }
        .widgetURL(DeluneLink.upgrades)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(count.map { "\($0) upgrades" } ?? "Upgrades")
    }
}

// MARK: - Identify

/// One tap into listening, on the Lock Screen.
struct IdentifyAccessoryView: View {
    var body: some View {
        ZStack {
            AccessoryWidgetBackground()
            Image(systemName: "waveform")
                .font(.system(size: 24, weight: .semibold))
        }
        .widgetURL(DeluneLink.identify)
        .accessibilityLabel("Identify a song")
    }
}

// MARK: - Bits

/// Asks the app for fresh data without leaving the Home Screen (`RefreshWidgetsIntent`).
struct WidgetRefreshButton: View {
    var body: some View {
        Button(intent: RefreshWidgetsIntent()) {
            Image(systemName: "arrow.clockwise")
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(WidgetStyle.inkSecondary)
                .frame(width: 28, height: 28)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Refresh")
        .padding(.vertical, -6)
        .padding(.trailing, -6)
    }
}

/// An artist's photo in a circle, or their initial.
struct WidgetAvatar: View {
    var data: Data?
    var name: String

    var body: some View {
        Group {
            if let data, let image = UIImage(data: data) {
                Image(uiImage: image)
                    .resizable()
                    .widgetAccentedRenderingMode(.accentedDesaturated)
                    .scaledToFill()
            } else {
                ZStack {
                    Color.white.opacity(0.22)
                    Text(name.prefix(1).uppercased())
                        .font(WidgetStyle.plex(18, .semibold))
                        .foregroundStyle(.white)
                }
            }
        }
        .clipShape(Circle())
        .overlay(Circle().strokeBorder(.white.opacity(0.85), lineWidth: 1.5))
        .shadow(color: .black.opacity(0.3), radius: 6, y: 2)
    }
}

/// A release day in a word or two: "Today", "Yesterday", "Tuesday", "12 Dec"; "Friday" or
/// "3 Jan" ahead.
enum WidgetDay {
    static func label(_ day: Date, now: Date, calendar: Calendar = .current) -> String {
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: day)).day ?? 0
        func style(_ calendar: Calendar) -> Date.FormatStyle {
            Date.FormatStyle(locale: calendar.locale ?? .current, calendar: calendar, timeZone: calendar.timeZone)
        }
        switch days {
        case 0: return "Today"
        case -1: return "Yesterday"
        case 1: return "Tomorrow"
        case -6 ... -2, 2...6: return day.formatted(style(calendar).weekday(.wide))
        default: return day.formatted(style(calendar).day().month(.abbreviated))
        }
    }
}

/// When there's nothing to show: a glyph and a few words, quiet.
struct WidgetMessage: View {
    var text: String
    var symbol: String
    var family: WidgetFamily

    /// The build has no App Group: tapping opens the app, which is all the widget can do.
    static func openApp(_ family: WidgetFamily) -> WidgetMessage {
        WidgetMessage(text: "Open delune", symbol: "moon", family: family)
    }

    var body: some View {
        if family == .accessoryCircular {
            ZStack {
                AccessoryWidgetBackground()
                Image(systemName: symbol).font(.system(size: 20, weight: .semibold))
            }
            .accessibilityLabel(text)
        } else {
            VStack(alignment: family == .accessoryRectangular ? .leading : .center, spacing: 8) {
                Image(systemName: symbol)
                    .font(.system(size: 22, weight: .medium))
                    .foregroundStyle(family.isAccessory ? Color.primary : WidgetStyle.inkSecondary)
                Text(text)
                    .font(WidgetStyle.plex(14, .medium))
                    .foregroundStyle(family.isAccessory ? Color.primary : WidgetStyle.inkSecondary)
                    .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

extension WidgetFamily {
    var isAccessory: Bool {
        self == .accessoryCircular || self == .accessoryRectangular || self == .accessoryInline
    }
}
