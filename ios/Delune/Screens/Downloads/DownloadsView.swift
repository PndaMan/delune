import SwiftUI

struct DownloadsView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router
    @State private var confirmingRemove: DownloadJob?
    @State private var openHunt: Hunt?

    private var model: DownloadsModel { app.downloads }
    private var hunts: [Hunt] { app.hunts.active }

    var body: some View {
        NavigationStack {
            Group {
                if !model.loaded && model.jobs.isEmpty && hunts.isEmpty {
                    ScrollView {
                        PageTitle("Downloads").padding(.horizontal, Spacing.page)
                        if let error = model.error {
                            ErrorState(error) { Task { await model.refresh() } }
                        } else {
                            LoadingState()
                        }
                    }
                } else if model.active.isEmpty && hunts.isEmpty {
                    ScrollView {
                        PageTitle("Downloads") { wishlistButton }.padding(.horizontal, Spacing.page)
                        EmptyState("Nothing downloading", actionTitle: "Find an album") { router.go(.tab(.search)) }
                    }
                } else {
                    list
                }
            }
            .nightSky()
            .deluneTopBar("Downloads")
        }
        .confirmationDialog(
            confirmingRemove?.isRunning == true ? "Cancel this download?" : "Remove this download and its files?",
            isPresented: Binding(get: { confirmingRemove != nil }, set: { if !$0 { confirmingRemove = nil } }),
            titleVisibility: .visible,
            presenting: confirmingRemove
        ) { job in
            Button(job.isRunning ? "Cancel download" : "Remove", role: .destructive) {
                Task { await model.remove(job) }
            }
        }
        .sheet(item: $openHunt) { hunt in
            HuntDetailView(huntID: hunt.id, fallback: hunt)
        }
    }

    /// The wishlist, with a dot while it's still looking for something.
    @ViewBuilder
    private var wishlistButton: some View {
        if app.me?.permissions.download ?? true {
            Button { router.showingWishlist = true } label: {
                Image(systemName: "list.star")
                    .overlay(alignment: .topTrailing) {
                        if app.wishlist.waiting > 0 { UnreadDot(size: 7).offset(x: 4, y: -3) }
                    }
            }
            .buttonStyle(.glass)
            .buttonBorderShape(.circle)
            .controlSize(.large)
            .accessibilityLabel("Wishlist")
        }
    }

    private var list: some View {
        ScrollViewReader { proxy in
            List {
                PageTitle("Downloads") { wishlistButton }
                    .flatListRow()
                    .listRowSeparator(.hidden)
                if !hunts.isEmpty {
                    Section {
                        ForEach(hunts) { hunt in
                            Button { openHunt = hunt } label: { HuntRow(hunt: hunt) }
                                .buttonStyle(.plain)
                                .id(hunt.id)
                                .flatListRow()
                        }
                    } header: {
                        SectionHeader("Best copies")
                    }
                }
                Section {
                    jobRows
                } header: {
                    if !hunts.isEmpty && !model.active.isEmpty { SectionHeader("Queue") }
                }
            }
            .listStyle(.plain)
            .listSectionSeparator(.hidden)
            .refreshable {
                Haptics.light()
                await model.refresh()
                await app.hunts.refresh()
                await app.wishlist.refresh()
            }
            .onChange(of: router.huntsFocus) { scrollToHunts(proxy) }
        }
    }

    /// Notifications about hunts land here: show them first.
    private func scrollToHunts(_ proxy: ScrollViewProxy) {
        guard let first = hunts.first else { return }
        withAnimation { proxy.scrollTo(first.id, anchor: .top) }
    }

    @ViewBuilder
    private var jobRows: some View {
        ForEach(model.active) { job in
            DownloadRow(job: job, speed: model.speeds[job.id])
                .flatListRow()
                .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                    Button(role: .destructive) { confirmingRemove = job } label: {
                        Label("Remove", systemImage: "trash")
                    }
                    if job.isRunning {
                        Button { Task { await model.stop(job) } } label: {
                            Label("Stop", systemImage: "pause.fill")
                        }
                        .tint(.statusWait)
                    } else if job.isStopped {
                        Button { Task { await model.resume(job) } } label: {
                            Label("Resume", systemImage: "play.fill")
                        }
                        .tint(.brand)
                    }
                }
                .swipeActions(edge: .leading) {
                    if job.status != .ready {
                        Button { Task { await model.anotherSource(job) } } label: {
                            Label("Someone else", systemImage: "arrow.triangle.2.circlepath")
                        }
                        .tint(.wash)
                    }
                }
                .contextMenu { menu(for: job) }
        }
    }

    @ViewBuilder
    private func menu(for job: DownloadJob) -> some View {
        if job.status == .ready {
            Button { router.go(.tab(.review)) } label: { Label("Review", systemImage: "checkmark.seal") }
        }
        if job.isRunning {
            Button { Task { await model.stop(job) } } label: { Label("Stop", systemImage: "pause") }
            if job.status == .queued, job.waitingForSlot != nil {
                Button { Task { await model.prioritise(job) } } label: { Label("Start next", systemImage: "arrow.up.to.line") }
            }
        } else if job.isStopped {
            Button { Task { await model.resume(job) } } label: { Label("Resume", systemImage: "play") }
        }
        if job.status != .ready {
            Button { Task { await model.anotherSource(job) } } label: {
                Label("Try someone else", systemImage: "arrow.triangle.2.circlepath")
            }
        }
        Button(role: .destructive) { confirmingRemove = job } label: {
            Label(job.isRunning ? "Cancel" : "Remove", systemImage: "trash")
        }
    }
}

private struct DownloadRow: View {
    let job: DownloadJob
    let speed: Double?

    var body: some View {
        FlatRow(
            Format.albumName(job.title), detail: job.parent, note: JobDescription.describe(job), noteStyle: statusColor
        ) {
            CoverArt.folder(
                artist: job.parent, album: job.title, size: CoverSize.row,
                progress: job.isRunning ? job.progress : nil)
        } trailing: {
            if job.status == .downloading, let speed, speed >= 1 {
                Text(Format.speed(speed))
                    .font(.plex(.footnote))
                    .monospacedDigit()
                    .foregroundStyle(.inkSecondary)
            }
        }
    }

    private var statusColor: Color {
        switch job.status {
        case .ready: .statusGood
        case .failed: .danger
        default: .inkSecondary
        }
    }
}
