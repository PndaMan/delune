import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// Albums people asked for, and the admins' yes or no (web: lib/requests.ts).
@MainActor
@Observable
final class RequestsModel {
    @OnePerLaunch static var shared = RequestsModel()

    private(set) var requests: [MusicRequest] = []
    private(set) var loaded = false
    var error: String? = nil

    private var app: AppModel { AppModel.shared }

    /// Newest first.
    var sorted: [MusicRequest] { requests.sorted { $0.requestedAt > $1.requestedAt } }

    /// Waiting on an admin.
    var pending: [MusicRequest] { sorted.filter { $0.status == .pending } }

    /// What Downloads shows at the top: pending ones for admins; your own still on the way otherwise.
    var current: [MusicRequest] {
        if app.canApprove { return pending }
        let me = app.me?.username
        return sorted.filter {
            $0.requestedBy == me && [.pending, .searching, .downloading, .review].contains($0.status)
        }
    }

    func refresh() async {
        do {
            requests = try await app.api { try await $0.requests() }.filter { Removals.shared.keeps($0.id) }
            loaded = true
            error = nil
        } catch {
            if !loaded { self.error = APIError.message(error) }
        }
    }

    func decide(_ request: MusicRequest, approve: Bool, reason: String? = nil) async {
        let id = request.id
        let reason = reason?.trimmingCharacters(in: .whitespacesAndNewlines)
        // The row flips at once (no spinner); back, with why, if the server says no.
        let before = requests.first { $0.id == id }
        if let index = requests.firstIndex(where: { $0.id == id }) {
            withAnimation(.smooth(duration: 0.25)) {
                requests[index].status = approve ? .searching : .declined
                requests[index].decidedBy = app.me?.username
                if !approve, let reason, !reason.isEmpty { requests[index].reason = reason }
            }
        }
        approve ? Haptics.success() : Haptics.impact()
        do {
            let updated = try await app.api {
                try await $0.decideRequest(id, approve: approve, reason: reason?.isEmpty == false ? reason : nil)
            }
            if let index = requests.firstIndex(where: { $0.id == id }) { requests[index] = updated }
            error = nil
        } catch {
            if let before, let index = requests.firstIndex(where: { $0.id == id }) {
                withAnimation(.smooth(duration: 0.25)) { requests[index] = before }
            }
            Toasts.shared.error(APIError.message(error))
        }
        // Approved without a copy, it's an album hunt now.
        await app.downloads.refresh()
        await app.hunts.refresh()
    }

    /// Withdraws it (or, for managers, removes anyone's) at once with Undo. A search it started
    /// stops with it, when the toast goes.
    func remove(_ request: MusicRequest) {
        let id = request.id
        let before = requests
        Removals.shared.runWithUndo(
            "Removed", id: id,
            take: { requests.removeAll { $0.id == id } },
            putBack: { [weak self] in
                guard let self, !self.requests.contains(where: { $0.id == id }),
                      let old = before.first(where: { $0.id == id }) else { return }
                self.requests.insert(old, at: min(before.firstIndex { $0.id == id } ?? 0, self.requests.count))
            },
            { [weak self] in
                guard let self else { return }
                try await self.app.api { try await $0.removeRequest(id) }
            },
            then: { [weak self] in
                await self?.refresh()
                await self?.app.wishlist.refresh()
                await self?.app.hunts.refresh()
            }
        )
    }

    func reset() {
        requests = []
        loaded = false
    }
}

#if canImport(SwiftUI)
/// One request: cover, who asked, where it's got to, and (for admins) approve or decline.
struct RequestRow: View {
    let request: MusicRequest
    var onDecline: (MusicRequest) -> Void

    @Environment(AppModel.self) private var app
    private var model: RequestsModel { RequestsModel.shared }

    private var mine: Bool { request.requestedBy == app.me?.username }
    private var canDecide: Bool { app.canApprove && request.status == .pending }

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.s) {
            // Cover and words open the album, pushed in Downloads; Approve keeps its own taps.
            Button {
                DownloadsNavigation.shared.openAlbum(title: request.title, artist: request.artist)
            } label: {
                about
            }
            .buttonStyle(.row)
            if canDecide { decideButtons }
        }
        .animation(.smooth, value: request.status)
    }

    private var about: some View {
        HStack(alignment: .center, spacing: Spacing.s) {
            CoverArt.album(request.cover, artist: request.artist, album: request.title, size: CoverSize.row)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(request.title)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text(detail)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                // Where it's got to, in its colour, with their note or the reason on the same line.
                // The Approve button already says it's waiting.
                if let line = stateLine {
                    line
                        .font(.plex(.detail))
                        .foregroundStyle(.inkSecondary)
                        // A decline's reason is for the requester to read whole.
                        .lineLimit(request.status == .declined ? 2 : 1)
                }
            }
            Spacer(minLength: Spacing.xs)
        }
        .padding(.vertical, Spacing.xs)
        .contentShape(Rectangle())
    }

    /// Approve on the row; Decline is a swipe or a long press away.
    private var decideButtons: some View {
        // Optimistic: the row turns to "searching" at once, so the button needs no spinner.
        Button("Approve") { Task { await model.decide(request, approve: true) } }
            // One per row, so not filled: a list of filled buttons has no first thing.
            .rowButton()
            .tint(.brand)
    }

    /// "Declined by Sam: already in the library", "Pending, “for the road trip”".
    private var stateLine: Text? {
        let note = request.note.flatMap { $0.isEmpty ? nil : "\u{201C}\($0)\u{201D}" }
        let reason = request.status == .declined ? request.reason.flatMap { $0.isEmpty ? nil : $0 } : nil
        let extra = reason.map { ": \($0)" } ?? note.map { ", \($0)" } ?? ""
        if canDecide { return note.map { Text($0) } }
        return Text("\(Text(status).foregroundStyle(statusColor))\(extra)")
    }

    private var detail: String {
        var parts = [request.artist ?? "Unknown artist"]
        if !mine { parts.append("for \(request.requestedBy.firstName)") }
        return parts.joined(separator: ", ")
    }

    private var status: String {
        guard let by = request.decidedBy, request.status != .pending else { return request.statusLabel }
        if request.status == .declined { return "Declined by \(by.firstName)" }
        return request.statusLabel
    }

    private var statusColor: Color {
        switch request.status {
        // Waiting on someone else is neutral; declined needs a new plan (orange); only a failure is red.
        case .declined: .warning
        case .failed: .danger
        case .available: .statusGood
        default: .statusBusy
        }
    }
}

/// Swipe actions and the menu for a request row.
struct RequestActions: ViewModifier {
    let request: MusicRequest
    var onDecline: (MusicRequest) -> Void

    @Environment(AppModel.self) private var app
    private var model: RequestsModel { RequestsModel.shared }

    private var mine: Bool { request.requestedBy == app.me?.username }

    func body(content: Content) -> some View {
        content
            .swipeActions(edge: .leading, allowsFullSwipe: true) {
                if app.canApprove, request.status == .pending {
                    Button { Task { await model.decide(request, approve: true) } } label: {
                        Label("Approve", systemImage: "checkmark")
                    }
                    .tint(.brand)
                }
            }
            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                if app.canApprove, request.status == .pending {
                    Button { onDecline(request) } label: { Label("Decline", systemImage: "xmark") }
                        .tint(.danger)
                }
                if mine || app.canApprove {
                    Button(role: .destructive) { model.remove(request) } label: {
                        Label("Remove", systemImage: "minus.circle")
                    }
                }
            }
            .contextMenu {
                if app.canApprove, request.status == .pending {
                    Button { Task { await model.decide(request, approve: true) } } label: {
                        Label("Approve", systemImage: "checkmark")
                    }
                    Button { onDecline(request) } label: { Label("Decline", systemImage: "xmark") }
                }
                Button { Router.shared.search(request.query) } label: {
                    Label("Search for it", systemImage: "magnifyingglass")
                }
                if mine || app.canApprove {
                    Divider()
                    Button(role: .destructive) { model.remove(request) } label: {
                        Label("Remove", systemImage: "minus.circle")
                    }
                }
            }
    }
}

/// Asks why, then declines. The reason is optional and the requester sees it.
struct DeclineReasonAlert: ViewModifier {
    @Binding var request: MusicRequest?
    @State private var reason = ""

    func body(content: Content) -> some View {
        content.alert(
            "Decline \(request?.title ?? "this")?",
            isPresented: Binding(get: { request != nil }, set: { if !$0 { request = nil; reason = "" } })
        ) {
            TextField("Why not? They'll see it", text: $reason)
            Button("Keep it", role: .cancel) { request = nil; reason = "" }
            Button("Decline", role: .destructive) {
                if let request {
                    let why = reason
                    Task { await RequestsModel.shared.decide(request, approve: false, reason: why) }
                }
                request = nil
                reason = ""
            }
        }
    }
}

/// Every request: admins approve here; everyone sees where theirs have got to.
struct RequestsView: View {
    @Environment(AppModel.self) private var app
    @State private var declining: MusicRequest?
    private var model: RequestsModel { RequestsModel.shared }

    var body: some View {
        List {
            PageTitle("Requests").titleRow()
            if model.loaded, let error = model.error {
                Text(error).font(.plex(.detail)).foregroundStyle(.danger).titleRow()
            }
            if model.sorted.isEmpty {
                Group {
                    if model.loaded {
                        EmptyState("No requests", illumination: 0.3)
                    } else if let error = model.error {
                        ErrorState(message: error, retrying: { await model.refresh() })
                    } else {
                        LoadingState(inList: true)
                    }
                }
                .titleRow()
            } else {
                let waiting = model.pending
                let rest = model.sorted.filter { $0.status != .pending }
                if !waiting.isEmpty {
                    Section {
                        rows(waiting)
                    } header: {
                        SectionHeader(app.canApprove ? "Waiting for you" : "Waiting", inList: true)
                    }
                }
                if !rest.isEmpty {
                    Section {
                        rows(rest)
                    } header: {
                        SectionHeader("Earlier", inList: true)
                    }
                }
            }
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .detailPage("Requests")
        .refreshable {
            Haptics.impact()
            await model.refresh()
        }
        .modifier(DeclineReasonAlert(request: $declining))
        .task { await model.refresh() }
    }

    private func rows(_ requests: [MusicRequest]) -> some View {
        ForEach(requests) { request in
            RequestRow(request: request) { declining = $0 }
                .modifier(RequestActions(request: request) { declining = $0 })
                .flatListRow()
        }
    }
}
#endif
