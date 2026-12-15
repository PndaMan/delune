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
                    if let error = model.error {
                        ContentUnavailableView("Couldn't load downloads", systemImage: "wifi.slash", description: Text(error))
                    } else {
                        ProgressView()
                    }
                } else if model.active.isEmpty && hunts.isEmpty {
                    ContentUnavailableView("Nothing downloading", systemImage: "arrow.down.circle")
                } else {
                    list
                }
            }
            .navigationTitle("Downloads")
            .toolbar {
                if app.me?.permissions.download ?? true {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button { router.showingWishlist = true } label: {
                            Image(systemName: "list.star")
                                .overlay(alignment: .topTrailing) {
                                    if app.wishlist.waiting > 0 {
                                        Circle().fill(Color.accentColor).frame(width: 7, height: 7).offset(x: 3, y: -2)
                                    }
                                }
                        }
                        .accessibilityLabel("Wishlist")
                    }
                }
            }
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

    private var list: some View {
        ScrollViewReader { proxy in
            List {
                if !hunts.isEmpty {
                    Section {
                        ForEach(hunts) { hunt in
                            Button { openHunt = hunt } label: { HuntRow(hunt: hunt) }
                                .buttonStyle(.plain)
                                .id(hunt.id)
                        }
                    } header: {
                        SectionTitle("Best copies")
                    }
                }
                Section {
                    jobRows
                } header: {
                    if !hunts.isEmpty && !model.active.isEmpty { SectionTitle("Queue") }
                }
            }
            .listStyle(.plain)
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
                .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                    Button(role: .destructive) { confirmingRemove = job } label: {
                        Label("Remove", systemImage: "trash")
                    }
                    if job.isRunning {
                        Button { Task { await model.stop(job) } } label: {
                            Label("Stop", systemImage: "pause.fill")
                        }
                        .tint(.orange)
                    } else if job.isStopped {
                        Button { Task { await model.resume(job) } } label: {
                            Label("Resume", systemImage: "play.fill")
                        }
                        .tint(Color.accentColor)
                    }
                }
                .swipeActions(edge: .leading) {
                    if job.status != .ready {
                        Button { Task { await model.anotherSource(job) } } label: {
                            Label("Someone else", systemImage: "arrow.triangle.2.circlepath")
                        }
                        .tint(.indigo)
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
        HStack(alignment: .top, spacing: 14) {
            FolderArtwork(artist: job.parent, album: job.title, cornerRadius: 10)
                .frame(width: 56, height: 56)
            VStack(alignment: .leading, spacing: 5) {
                Text(job.title)
                    .font(.body.weight(.semibold))
                    .lineLimit(1)
                if let parent = job.parent {
                    Text(parent)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                if job.isRunning || job.status == .failed {
                    ProgressView(value: job.progress)
                        .tint(job.status == .failed ? Color.red : Color.accentColor)
                        .padding(.vertical, 2)
                }
                HStack(spacing: 8) {
                    Text(JobDescription.describe(job))
                        .foregroundStyle(statusColor)
                        .lineLimit(2)
                    Spacer(minLength: 4)
                    if job.status == .downloading, let speed, speed >= 1 {
                        Text(Format.speed(speed))
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                    }
                }
                .font(.footnote)
            }
        }
        .padding(.vertical, 4)
    }

    private var statusColor: Color {
        switch job.status {
        case .ready: .green
        case .failed: .red
        default: .secondary
        }
    }
}
