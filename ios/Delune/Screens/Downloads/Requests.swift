import Foundation
import Observation
import SwiftUI

/// Albums people asked for, and the admins' yes or no (web: lib/requests.ts).
@MainActor
@Observable
final class RequestsModel {
    static let shared = RequestsModel()

    private(set) var requests: [MusicRequest] = []
    private(set) var loaded = false
    /// Requests being approved or declined right now.
    private(set) var deciding: Set<String> = []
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
        deciding.insert(id)
        defer { deciding.remove(id) }
        do {
            let updated = try await app.api {
                try await $0.decideRequest(id, approve: approve, reason: reason?.isEmpty == false ? reason : nil)
            }
            if let index = requests.firstIndex(where: { $0.id == id }) { requests[index] = updated }
            approve ? Haptics.success() : Haptics.light()
            error = nil
        } catch {
            Haptics.error()
            self.error = APIError.message(error)
        }
        await app.downloads.refresh()
    }

    /// Withdraws it (or, for managers, removes anyone's). A search it started stops with it.
    func remove(_ request: MusicRequest) async {
        let id = request.id
        let before = requests
        await Removals.shared.run(
            "Couldn't remove", id: id,
            take: { requests.removeAll { $0.id == id } },
            putBack: { requests = before }
        ) {
            try await app.api { try await $0.removeRequest(id) }
        }
        await refresh()
        await app.wishlist.refresh()
    }

    func reset() {
        requests = []
        loaded = false
    }
}

/// One request: cover, who asked, where it's got to, and (for admins) approve or decline.
struct RequestRow: View {
    let request: MusicRequest
    var onDecline: (MusicRequest) -> Void

    @Environment(AppModel.self) private var app
    private var model: RequestsModel { RequestsModel.shared }

    private var mine: Bool { request.requestedBy == app.me?.username }
    private var canDecide: Bool { app.canApprove && request.status == .pending }

    var body: some View {
        HStack(alignment: .center, spacing: 14) {
            CoverArt.album(request.cover, artist: request.artist, album: request.title, size: CoverSize.row)
            VStack(alignment: .leading, spacing: 3) {
                Text(request.title)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text(detail)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                Text(status)
                    .font(.plex(.footnote))
                    .foregroundStyle(statusColor)
                    .lineLimit(2)
                if let note = request.note, !note.isEmpty {
                    Text("\u{201C}\(note)\u{201D}")
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(2)
                }
                if let reason = request.reason, request.status == .declined {
                    Text(reason)
                        .font(.plex(.footnote))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(2)
                }
            }
            Spacer(minLength: Spacing.xs)
            if canDecide { decideButtons }
        }
        .padding(.vertical, 10)
        .contentShape(Rectangle())
        .opacity(model.deciding.contains(request.id) ? 0.6 : 1)
        .animation(.smooth, value: request.status)
    }

    private var decideButtons: some View {
        HStack(spacing: Spacing.xs) {
            Button { onDecline(request) } label: {
                Image(systemName: "xmark").font(.system(size: 14, weight: .semibold))
            }
            .buttonStyle(.glass)
            .buttonBorderShape(.circle)
            .accessibilityLabel("Decline")
            Button { Task { await model.decide(request, approve: true) } } label: {
                Group {
                    if model.deciding.contains(request.id) {
                        ProgressView().tint(.onBrand)
                    } else {
                        Image(systemName: "checkmark").font(.system(size: 14, weight: .bold))
                    }
                }
            }
            .buttonStyle(.glassProminent)
            .buttonBorderShape(.circle)
            .tint(.brand)
            .accessibilityLabel("Approve")
        }
        .disabled(model.deciding.contains(request.id))
    }

    private var detail: String {
        var parts = [request.artist ?? "Unknown artist"]
        if !mine { parts.append("for \(request.requestedBy.firstName)") }
        if let quality = request.qualityLabel { parts.append(quality) }
        return parts.joined(separator: ", ")
    }

    private var status: String {
        guard let by = request.decidedBy, request.status != .pending else { return request.statusLabel }
        if request.status == .declined { return "Declined by \(by.firstName)" }
        return "\(request.statusLabel), approved by \(by.firstName)"
    }

    private var statusColor: Color {
        switch request.status {
        case .pending: .qualityHiRes
        case .declined, .failed: .danger
        case .available: .statusGood
        default: .ink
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
                    Button(role: .destructive) { Task { await model.remove(request) } } label: {
                        Label("Remove", systemImage: "trash")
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
                    Button(role: .destructive) { Task { await model.remove(request) } } label: {
                        Label("Remove", systemImage: "trash")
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
                        ErrorState(error) { Task { await model.refresh() } }
                    } else {
                        LoadingState()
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
                        SectionHeader(app.canApprove ? "Waiting for you" : "Waiting")
                    }
                }
                if !rest.isEmpty {
                    Section {
                        rows(rest)
                    } header: {
                        SectionHeader("Earlier")
                    }
                }
            }
        }
        .listStyle(.plain)
        .listSectionSeparator(.hidden)
        .nightSky()
        .detailPage("Requests")
        .refreshable {
            Haptics.light()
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
