import SwiftUI

/// The bell's sheet, like Notification Centre or an activity feed: flat rows by when, the cover
/// or the person first, a line and a time. Tap to go there; swipe to delete or mark read.
struct InboxView: View {
    @Environment(AppModel.self) private var app
    @State private var confirmingClear = false

    private var model: InboxModel { app.inbox }

    var body: some View {
        NavigationStack {
            content
                .navigationTitle("Notifications")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { toolbar }
                .confirmationDialog("Clear all notifications?", isPresented: $confirmingClear, titleVisibility: .visible) {
                    Button("Clear all", role: .destructive) { Task { await model.clear() } }
                }
        }
        .task { await model.refresh() }
    }

    @ViewBuilder
    private var content: some View {
        if model.items.isEmpty {
            // A sheet: no pull to refresh (a pull down closes it). Live updates keep it current.
            GeometryReader { proxy in
                ScrollView {
                    Group {
                        if model.loaded {
                            EmptyState("All quiet", illumination: 1)
                        } else if let error = model.error {
                            ErrorState(error) { Task { await model.refresh() } }
                        } else {
                            LoadingState()
                        }
                    }
                    .frame(maxWidth: .infinity, minHeight: proxy.size.height * 0.8)
                }
            }
        } else {
            List {
                ForEach(model.sections) { section in
                    Section {
                        ForEach(section.items) { item in
                            row(item)
                        }
                    } header: {
                        Text(section.period.title)
                            .font(.plex(size: 17, weight: .semibold, relativeTo: .headline))
                            .foregroundStyle(.ink)
                            .textCase(nil)
                            .padding(.top, section.id == model.sections.first?.id ? 0 : Spacing.m)
                            .accessibilityAddTraits(.isHeader)
                    }
                }
            }
            .listStyle(.plain)
            .listSectionSeparator(.hidden)
            .contentMargins(.top, 0, for: .scrollContent)
            .scrollContentBackground(.hidden)
            .animation(.smooth, value: model.items)
        }
    }

    /// The hunt a free FLAC notification offers, while it's still on offer to you.
    private func freeOffer(_ item: InboxItem) -> (Hunt, FreeOffer)? {
        guard item.kind == "free-flac", let id = item.hunt, let hunt = app.hunts.hunt(id: id),
              let offer = hunt.freeOffer, offer.fetchable, hunt.mayGetFree(app.me) else { return nil }
        return (hunt, offer)
    }

    private func row(_ item: InboxItem) -> some View {
        let free = freeOffer(item)
        // Get sits beside the row's button, so each takes its own taps.
        return HStack(spacing: Spacing.xs) {
            Button {
                Haptics.light()
                model.open(item)
            } label: {
                InboxRow(item: item, showsDot: free == nil)
            }
            .buttonStyle(.plain)
            if let free {
                FreeGetButton(hunt: free.0, offer: free.1) {
                    Task { await model.markRead(item) }
                }
            }
        }
        .flatListRow()
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            Button("Delete", systemImage: "trash", role: .destructive) {
                Task { await model.delete(item) }
            }
        }
        .swipeActions(edge: .leading, allowsFullSwipe: true) {
            if !item.read {
                Button("Mark read", systemImage: "envelope.open") {
                    Task { await model.markRead(item) }
                }
                .tint(.brand)
            }
        }
        .accessibilityAction(named: "Delete") { Task { await model.delete(item) } }
    }

    /// Mark all read and Clear all, under ⋯.
    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        if !model.items.isEmpty {
            ToolbarItem(placement: .topBarTrailing) {
                MoreMenu {
                    if model.unread > 0 {
                        Button { Task { await model.markAllRead() } } label: {
                            Label("Mark all read", systemImage: "envelope.open")
                        }
                    }
                    Button(role: .destructive) { confirmingClear = true } label: {
                        Label("Clear all", systemImage: "trash")
                    }
                }
            }
        }
    }
}

/// One notification: the cover or the person, the album in bold, a few words on what happened,
/// and when.
struct InboxRow: View {
    let item: InboxItem
    var showsDot = true

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            InboxArtwork(item: item)
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
                    Text(InboxText.headline(item))
                        .font(.plex(size: 15, weight: item.read ? .medium : .semibold, relativeTo: .body))
                        .foregroundStyle(item.read ? Color.inkSecondary : Color.ink)
                        .lineLimit(2)
                    Spacer(minLength: 0)
                    Text(InboxText.time(item.at))
                        .font(.plex(.footnote))
                        .foregroundStyle(Color.inkTertiary)
                        .monospacedDigit()
                }
                if let note = InboxText.note(item) {
                    Text(note)
                        .font(.plex(.detail))
                        .foregroundStyle(InboxText.isProblem(item.kind) ? Color.danger : Color.inkSecondary)
                        .lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if showsDot {
                UnreadDot()
                    .opacity(item.read ? 0 : 1)
            }
        }
        .padding(.vertical, 10)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(InboxText.spoken(item))
    }
}

/// What leads a row: the person's picture for things people did, else the album's cover, else
/// a quiet symbol for the kind.
struct InboxArtwork: View {
    let item: InboxItem
    var size: CGFloat = 44

    var body: some View {
        Group {
            if let actor = item.actor {
                AvatarView(username: actor, version: item.actorAvatar, size: size)
            } else if let cover = item.cover {
                CoverArt(cover, size: size, cornerRadius: Radius.md)
            } else if let album = item.album {
                CoverArt.folder(artist: item.artist, album: album, size: size, cornerRadius: Radius.md)
            } else {
                Image(systemName: InboxText.symbol(item.kind))
                    .font(.system(size: 17, weight: .medium))
                    .foregroundStyle(InboxText.tint(item.kind))
                    .frame(width: size, height: size)
                    .background(.washMuted, in: Circle())
            }
        }
        .overlay(alignment: .bottomTrailing) {
            // Something went wrong: a small mark on the cover, so it reads at a glance.
            if InboxText.isProblem(item.kind), item.actor != nil || item.album != nil || item.cover != nil {
                Image(systemName: "exclamationmark")
                    .font(.system(size: 9, weight: .heavy))
                    .foregroundStyle(.onBrand)
                    .frame(width: 18, height: 18)
                    .background(.danger, in: Circle())
                    .overlay(Circle().stroke(.ground, lineWidth: 2))
                    .offset(x: 4, y: 4)
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// How a notification reads. Pure, so it's tested.
enum InboxText {
    /// The bold line: the album when it's about one, else the server's title. A diary
    /// prompt keeps its own words ("Rate Kid A?").
    static func headline(_ item: InboxItem) -> String {
        guard item.kind != "diary-added", let album = item.album?.trimmingCharacters(in: .whitespaces), !album.isEmpty
        else { return item.title }
        return album
    }

    /// A few words on what happened, the same for every notification of a kind, plus what only
    /// the server knows: who did it, a request's note, a decline's reason, a playlist's tally.
    static func note(_ item: InboxItem) -> String? {
        let detail = item.detail?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
        let who = item.actor?.firstName
        switch item.kind {
        case "review-ready": return "Ready to review"
        case "pick-a-copy": return "Pick a copy"
        case "download-failed": return "Not found"
        case "request-approved": return who.map { "Approved by \($0)" } ?? "Approved"
        case "imported": return who.map { "Added by \($0)" } ?? "Added"
        case "new-release": return item.artist.map { "New from \($0)" } ?? detail
        case "request-new":
            let wrote = item.detail.flatMap { requestNote($0, actor: item.actor) }
            switch (who, wrote) {
            case let (who?, wrote?): return "\(who): \u{201C}\(wrote)\u{201D}"
            case let (nil, wrote?): return "\u{201C}\(wrote)\u{201D}"
            case let (who?, nil): return "Asked by \(who)"
            case (nil, nil): return detail
            }
        case "request-declined":
            let reason = detail.map { $0.hasPrefix("Declined: ") ? String($0.dropFirst(10)) : $0 }
                .flatMap { $0 == "Declined" ? nil : $0 }
            return reason.map { "Declined: \($0)" } ?? "Declined"
        case "playlist-done":
            return detail.map { $0.hasSuffix(".") ? String($0.dropLast()).capitalisedFirst : $0.capitalisedFirst }
        default: return detail
        }
    }

    /// What someone wrote with their request, without the "maya: " the server puts first.
    private static func requestNote(_ detail: String, actor: String?) -> String? {
        let text = detail.trimmingCharacters(in: .whitespacesAndNewlines)
        if let actor {
            if text.hasPrefix(actor + ": ") { return String(text.dropFirst(actor.count + 2)).nilIfEmpty }
            if text == "Asked by \(actor)" || text == "\(actor) asked for it" { return nil }
        }
        return text.nilIfEmpty
    }

    /// "now", "4m", "3h", "2d", "3w", then the date.
    static func time(_ unix: Int64, now: Date = Date()) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unix))
        let seconds = max(0, now.timeIntervalSince(date))
        switch seconds {
        case ..<60: return "now"
        case ..<3600: return "\(Int(seconds / 60))m"
        case ..<86_400: return "\(Int(seconds / 3600))h"
        case ..<(7 * 86_400): return "\(Int(seconds / 86_400))d"
        case ..<(5 * 7 * 86_400): return "\(Int(seconds / (7 * 86_400)))w"
        default: return date.formatted(.dateTime.day().month(.abbreviated))
        }
    }

    static func spoken(_ item: InboxItem) -> String {
        var words = [headline(item)]
        if let note = note(item) { words.append(note) }
        words.append(When.short(item.at))
        if !item.read { words.insert("Unread", at: 0) }
        return words.joined(separator: ", ")
    }

    static func isProblem(_ kind: String) -> Bool {
        ["download-failed", "request-declined", "server-problem"].contains(kind)
    }

    static func tint(_ kind: String) -> Color {
        switch kind {
        case "download-failed", "request-declined", "server-problem": .danger
        case "imported", "request-approved", "free-flac": .statusGood
        case "pick-a-copy", "diary-added": .qualityHiRes
        default: .brand
        }
    }

    static func symbol(_ kind: String) -> String {
        switch kind {
        case "review-ready": "tray"
        case "download-failed": "exclamationmark.circle"
        case "imported": "checkmark.circle"
        case "new-release": "music.note"
        case "request-new": "plus.bubble"
        case "request-approved": "checkmark.circle"
        case "request-declined": "xmark"
        case "pick-a-copy": "checklist"
        case "playlist-done": "music.note.list"
        case "server-problem": "exclamationmark.icloud"
        case "free-flac": "arrow.down.circle"
        case "upgrade-found": "arrow.up.circle"
        case "diary-added": "star"
        default: "bell"
        }
    }
}

private extension String {
    var nilIfEmpty: String? { isEmpty ? nil : self }

    var capitalisedFirst: String {
        guard let first else { return self }
        return first.uppercased() + dropFirst()
    }
}

#Preview {
    Color.clear
        .nightSky()
        .glassSheet(isPresented: .constant(true)) { InboxView() }
        .environment(AppModel.shared)
        .environment(Router.shared)
}
