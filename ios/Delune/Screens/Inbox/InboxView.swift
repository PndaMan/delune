import SwiftUI

/// The bell's sheet, like Notification Centre or an activity feed: flat rows by when, the cover
/// or the person first, a line and a time. Tap to go there; swipe to delete or mark read. One
/// ⋯ marks it all read, or Clear empties it, at once, with Undo in a toast (Mail).
struct InboxView: View {
    @Environment(AppModel.self) private var app

    private var model: InboxModel { app.inbox }

    var body: some View {
        NavigationStack {
            content
                .sheetBar("Notifications")
                .toolbar { toolbar }
        }
        .task { await model.refresh() }
        // Half-height glass over Explore's bright covers let them show through the rows; a smoked
        // surface keeps the text at its contrast (HIG Materials: dim clear glass over bright art).
        .presentationBackground(Color.surface.opacity(0.86))
    }

    @ViewBuilder
    private var content: some View {
        if model.items.isEmpty {
            // A sheet: no pull to refresh (a pull down closes it). Live updates keep it current.
            GeometryReader { proxy in
                ScrollView {
                    SheetTitle("Notifications").padding(.horizontal, Spacing.page)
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
                SheetTitle("Notifications").titleRow()
                ForEach(model.sections) { section in
                    Section {
                        ForEach(section.items) { item in
                            row(item)
                        }
                    } header: {
                        SectionHeader(section.period.title, inList: true)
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
                model.open(item)
            } label: {
                InboxRow(item: item, showsDot: free == nil)
            }
            .buttonStyle(.row)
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

    /// ⋯ as in Mail: Mark all read, and Clear, no question asked; the toast's Undo takes it back.
    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        if !model.items.isEmpty {
            ToolbarItem(placement: .topBarTrailing) {
                MoreMenu {
                    Button {
                        Task { await model.markAllRead() }
                    } label: {
                        Label("Mark all read", systemImage: "envelope.open")
                    }
                    .disabled(model.unread == 0)
                    Button(role: .destructive) {
                        Task { await model.clear() }
                    } label: {
                        Label("Clear", systemImage: "trash")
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
        HStack(alignment: .center, spacing: Spacing.s) {
            InboxArtwork(item: item)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
                    Text(InboxText.headline(item))
                        .font(.plex(.body, weight: item.read ? .medium : .semibold))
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
                        .font(.plex(.footnote))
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
        .padding(.vertical, Spacing.s)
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
                    .font(.glyph(.headline, weight: .medium))
                    .foregroundStyle(InboxText.tint(item.kind))
                    .frame(width: size, height: size)
                    .background(.washMuted, in: Circle())
            }
        }
        .overlay(alignment: .bottomTrailing) {
            // Something went wrong: a small mark on the cover, so it reads at a glance.
            if InboxText.isProblem(item.kind), item.actor != nil || item.album != nil || item.cover != nil {
                Image(systemName: "exclamationmark")
                    .font(.system(size: 9, weight: .heavy)) // type-scale: fixed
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

#Preview {
    Color.clear
        .nightSky()
        .glassSheet(isPresented: .constant(true)) { InboxView() }
        .environment(AppModel.shared)
        .environment(Router.shared)
}
