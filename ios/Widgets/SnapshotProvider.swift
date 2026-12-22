import WidgetKit

/// The one timeline provider every delune widget uses: it reads the snapshot the app last wrote,
/// with its covers. The app reloads timelines when the snapshot changes, so a timeline is a single
/// entry; the refresh date is only a fallback for when the app hasn't run in a while.
struct SnapshotProvider: TimelineProvider {
    /// How long before WidgetKit asks again on its own.
    var refresh: TimeInterval = 30 * 60

    func placeholder(in context: Context) -> SnapshotEntry { .preview }

    func getSnapshot(in context: Context, completion: @escaping (SnapshotEntry) -> Void) {
        // The widget gallery shows sample albums until the app has written something.
        completion(context.isPreview ? (Self.current() ?? .preview) : (Self.current() ?? Self.empty))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<SnapshotEntry>) -> Void) {
        guard let entry = Self.current() else {
            completion(Timeline(entries: [Self.empty], policy: .after(Date().addingTimeInterval(refresh))))
            return
        }
        completion(Timeline(entries: Self.entries(from: entry), policy: .after(Date().addingTimeInterval(refresh))))
    }

    /// Now, and the moment its downloads go stale (they drop out then, rather than freezing).
    static func entries(from entry: SnapshotEntry) -> [SnapshotEntry] {
        var entries = [entry]
        if !entry.snapshot.downloads.isEmpty, entry.snapshot.downloadsGoStale > entry.date {
            var later = entry
            later.date = entry.snapshot.downloadsGoStale
            later.snapshot = entry.snapshot.asOf(later.date)
            entries.append(later)
        }
        return entries
    }

    /// What's on disk now, with every cover it names.
    static func current() -> SnapshotEntry? {
        guard let store = SnapshotStore.shared, let snapshot = store.read() else { return nil }
        let now = Date()
        return SnapshotEntry(date: now, snapshot: snapshot.asOf(now), images: store.images(for: snapshot))
    }

    /// Nothing written yet: the app hasn't run since installing, or it signed out.
    /// Without an App Group (see `DELUNE_APP_GROUP` in project.yml) it can only offer to open the app.
    static var empty: SnapshotEntry {
        SnapshotEntry(date: Date(), snapshot: .signedOut, linked: SnapshotStore.shared != nil)
    }
}
