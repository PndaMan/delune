import AppIntents
import SwiftUI
import WidgetKit

/// The widget extension: Home and Lock Screen widgets fed by the app's snapshot, and the Identify
/// control for Control Center, the Lock Screen and the Action button.
///
/// A new widget is a `Widget` here using `SnapshotProvider`, a view in `Shared/WidgetViews.swift`,
/// and its data in `WidgetSnapshot`; list its kind in `WidgetKind` so the app reloads it.
@main
struct DeluneWidgets: WidgetBundle {
    var body: some Widget {
        DownloadsWidget()
        PickWidget()
        RecentWidget()
        FollowedNewWidget()
        OutThisWeekWidget()
        IdentifyWidget()
        UpgradesWidget()
        IdentifyControl()
    }
}

struct DownloadsWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: WidgetKind.downloads, provider: SnapshotProvider(refresh: 15 * 60)) { entry in
            FamilyReader { family in
                DownloadsWidgetView(entry: entry, family: family)
                    .containerBackground(for: .widget) { WidgetSky() }
            }
        }
        .configurationDisplayName("Now downloading")
        .supportedFamilies([.systemSmall, .systemMedium, .accessoryCircular, .accessoryRectangular])
    }
}

struct PickWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: WidgetKind.pick, provider: SnapshotProvider()) { entry in
            PickWidgetView(entry: entry)
                .containerBackground(for: .widget) { PickWidgetView.background(entry) }
        }
        .configurationDisplayName("Pick of the day")
        .supportedFamilies([.systemSmall])
    }
}

struct RecentWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: WidgetKind.recent, provider: SnapshotProvider()) { entry in
            FamilyReader { family in
                RecentWidgetView(entry: entry, family: family)
                    .containerBackground(for: .widget) { WidgetSky() }
            }
        }
        .configurationDisplayName("Recently added")
        .supportedFamilies([.systemSmall, .systemMedium])
    }
}

struct FollowedNewWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: WidgetKind.followed, provider: SnapshotProvider()) { entry in
            FollowedNewWidgetView(entry: entry)
                .containerBackground(for: .widget) { FollowedNewWidgetView.background(entry) }
        }
        .configurationDisplayName("New from artists you follow")
        .supportedFamilies([.systemSmall])
    }
}

struct OutThisWeekWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: WidgetKind.week, provider: SnapshotProvider(refresh: 6 * 60 * 60)) { entry in
            OutThisWeekWidgetView(entry: entry)
                .containerBackground(for: .widget) { WidgetSky() }
        }
        .configurationDisplayName("Out this week")
        .supportedFamilies([.systemMedium])
    }
}

struct UpgradesWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: WidgetKind.upgrades, provider: SnapshotProvider(refresh: 6 * 60 * 60)) { entry in
            UpgradesAccessoryView(entry: entry)
                .containerBackground(for: .widget) { Color.clear }
        }
        .configurationDisplayName("Upgrades")
        .supportedFamilies([.accessoryCircular])
    }
}

struct IdentifyWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: WidgetKind.identify, provider: SnapshotProvider(refresh: 24 * 60 * 60)) { _ in
            IdentifyAccessoryView()
                .containerBackground(for: .widget) { Color.clear }
        }
        .configurationDisplayName("Identify")
        .supportedFamilies([.accessoryCircular])
    }
}

/// Control Center, the Lock Screen and the Action button: opens delune already listening.
struct IdentifyControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: WidgetKind.identifyControl) {
            ControlWidgetButton(action: OpenIdentifyIntent()) {
                Label("Identify", systemImage: "waveform")
            }
        }
        .displayName("Identify")
    }
}

/// The widget family, read where the view is drawn.
private struct FamilyReader<Content: View>: View {
    @Environment(\.widgetFamily) private var family
    private let content: (WidgetFamily) -> Content

    init(@ViewBuilder content: @escaping (WidgetFamily) -> Content) {
        self.content = content
    }

    var body: some View { content(family) }
}
