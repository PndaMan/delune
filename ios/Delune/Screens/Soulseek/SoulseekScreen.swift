import SwiftUI

/// The Soulseek tab, for people with the soulseek permission (spec C8-C15): sharing on or off and
/// upload slots, then people and their shares, private messages, rooms, and what goes out to
/// others. One big title, a glass switcher, flat rows on the night sky; conversations, rooms and
/// people push onto the tab's stack.
struct SoulseekScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @Environment(\.scenePhase) private var scenePhase
    @State private var model = SoulseekModel()
    @Namespace private var zoom
    @State private var appeared = false

    var body: some View {
        @Bindable var model = model
        List {
            VStack(alignment: .leading, spacing: Spacing.s) {
                PageTitle("Soulseek")
                SharingControls()
                SectionSwitcher(selection: $model.section, badges: [.messages: model.unreadMessages, .rooms: model.unreadRooms])
            }
            .listRowSeparator(.hidden)
            .flatListRow()
            .padding(.bottom, Spacing.xs)

            switch model.section {
            case .people:
                PeopleRows()
                if app.permissions?.search != false { BlockedRows() }
            case .messages: MessagesRows()
            case .rooms: RoomsRows()
            case .uploads: UploadsRows()
            }

            Color.clear.frame(height: Spacing.section)
                .listRowSeparator(.hidden)
                .flatListRow()
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .scrollDismissesKeyboard(.immediately)
        .nightSky()
        .refreshable { await refresh() }
        .deluneTopBar("Soulseek")
        .navigationDestination(for: SoulseekRoute.self) { route in
            Group {
                switch route {
                case .user(let username):
                    SoulseekUserView(username: username, zoom: zoom)
                case .conversation(let username):
                    ConversationView(username: username)
                case .room(let name):
                    RoomChatView(name: name)
                case .release(let candidate, let context):
                    ReleaseView(candidate: candidate, context: context)
                        .zoomDestination(id: candidate.id, in: zoom)
                }
            }
            .environment(model)
        }
        // A link that arrives while the tab shows opens at once.
        .onChange(of: router.pendingSoulseek) { _, link in
            guard appeared, let link else { return }
            model.follow(link)
            router.pendingSoulseek = nil
        }
        // Pushes wait until the stack is on screen: a chat pushed before that keeps the tab bar
        // under its compose bar (its `.toolbar(.hidden, for: .tabBar)` never takes).
        .task {
            // Once: coming back from a pushed chat runs this again.
            guard !appeared else { return }
            try? await Task.sleep(for: .milliseconds(300))
            appeared = true
            if let screen = DemoMode.screen { model.openDemo(screen) }
            if let link = router.pendingSoulseek {
                model.follow(link)
                router.pendingSoulseek = nil
            }
        }
        .confirmationDialog(
            "Block \(model.uploads.blocking ?? "")?",
            isPresented: Binding(get: { model.uploads.blocking != nil }, set: { if !$0 { model.uploads.blocking = nil } }),
            titleVisibility: .visible, presenting: model.uploads.blocking
        ) { username in
            Button("Block", role: .destructive) { Task { await model.uploads.block(username) } }
        } message: { _ in
            Text("They won't be able to download from you.")
        }
        .environment(model)
        .task { await model.loadAll() }
        .onTopic(["chat"]) { await model.loadOverview() }
        .onTopic(["favourites"]) { await model.loadFavourites() }
        .task(id: scenePhase == .active) {
            guard scenePhase == .active else { return }
            await model.live()
        }
        // Uploads poll only while they show.
        .task(id: model.section == .uploads && scenePhase == .active) {
            guard model.section == .uploads, scenePhase == .active else { return }
            await model.uploads.loadAll()
            await model.uploads.poll()
        }
        .onChange(of: model.uploads.period) { Task { await model.uploads.loadHistory() } }
    }

    private func refresh() async {
        switch model.section {
        case .people:
            await model.loadAll()
        case .messages:
            await model.loadOverview()
        case .rooms:
            try? await app.api { try await $0.refreshRooms() }
            await model.loadOverview()
        case .uploads:
            await model.uploads.loadAll()
        }
    }
}

/// People, Messages, Rooms, Uploads: a glass capsule with the chosen part lit, sliding between
/// them, and unread counts beside Messages and Rooms.
struct SectionSwitcher: View {
    @Binding var selection: SoulseekSection
    var badges: [SoulseekSection: Int]

    @Namespace private var lit

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 2) {
                ForEach(SoulseekSection.allCases) { section in
                    segment(section)
                }
            }
            .padding(4)
            .glassEffect(.regular, in: .capsule)
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
        .sensoryFeedback(.selection, trigger: selection)
    }

    private func segment(_ section: SoulseekSection) -> some View {
        let selected = section == selection
        let count = badges[section] ?? 0
        return Button {
            withAnimation(.smooth(duration: 0.32)) { selection = section }
        } label: {
            HStack(spacing: 6) {
                Text(section.title)
                if count > 0 {
                    Text(count > 99 ? "99+" : "\(count)")
                        .font(.plex(size: 11.5, weight: .semibold, relativeTo: .caption))
                        .monospacedDigit()
                        .foregroundStyle(.onBrand)
                        .padding(.horizontal, 6)
                        .frame(minWidth: 20, minHeight: 20)
                        .background(Capsule().fill(.brand))
                }
            }
            .font(.plex(size: 14, weight: selected ? .semibold : .regular, relativeTo: .subheadline))
            .foregroundStyle(selected ? Color.ink : Color.inkSecondary)
            .padding(.horizontal, 10)
            .frame(height: 36)
            .background {
                if selected {
                    Capsule()
                        .fill(Color.wash)
                        .matchedGeometryEffect(id: "lit", in: lit)
                }
            }
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityLabel(count > 0 ? "\(section.title), \(count) unread" : section.title)
    }
}

#Preview {
    NavigationStack { SoulseekScreen() }
        .environment(AppModel.shared)
        .environment(Router.shared)
}
