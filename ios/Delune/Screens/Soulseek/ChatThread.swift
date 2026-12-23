import SwiftUI
import UIKit

/// How a thread lays out: who said each line, where a run of lines from one person starts and
/// ends (they join into one bubble group within five minutes), and where a time goes between them.
struct ChatLine: Identifiable, Equatable {
    var message: ChatMessage
    /// Ours: sent from this delune.
    var mine: Bool
    var startsGroup: Bool
    var endsGroup: Bool
    /// A centred time above this line: the first line, and after a quiet quarter of an hour.
    var timeAbove: Bool
    /// Ours and not on the server yet: on its way, or it didn't go.
    var outgoing: Outbox.State? = nil
    var id: Int64 { message.id }
}

/// Lines typed here that the server hasn't shown back yet (Messages): each shows at once as
/// sending, turns red with a reason if it didn't go, and sends again on a tap. A sent line stays
/// until the same words come back from the server, so it never blinks out and in.
struct Outbox: Equatable {
    enum State: Equatable {
        case sending
        case failed(String)
        /// The server took it; waiting to see it in the thread.
        case sent
    }

    struct Item: Identifiable, Equatable {
        /// Below zero, so it never meets a server id.
        let id: Int64
        let text: String
        let at: Int64
        var state: State
    }

    private(set) var items: [Item] = []
    private var last: Int64 = 0

    /// Adds `text` as sending; its id.
    mutating func add(_ text: String, at: Int64) -> Int64 {
        last -= 1
        items.append(Item(id: last, text: text, at: at, state: .sending))
        return last
    }

    mutating func sent(_ id: Int64) { set(id, .sent) }
    mutating func failed(_ id: Int64, _ reason: String) { set(id, .failed(reason)) }

    /// A failed line's words to send again, now marked as sending; nil for any other line.
    mutating func resend(_ id: Int64) -> String? {
        guard let item = items.first(where: { $0.id == id }), case .failed = item.state else { return nil }
        set(id, .sending)
        return item.text
    }

    mutating func discard(_ id: Int64) { items.removeAll { $0.id == id } }

    /// Drops sent lines the thread now has: each of `mine` (our lines from the server) accounts
    /// for one sent line with the same words.
    mutating func settle(with mine: [ChatMessage]) {
        var unclaimed = mine
        items.removeAll { item in
            guard item.state == .sent,
                  let match = unclaimed.firstIndex(where: { $0.text == item.text && $0.at >= item.at - Self.clockSlack })
            else { return false }
            unclaimed.remove(at: match)
            return true
        }
    }

    /// The phone's clock and the server's may disagree by this much.
    static let clockSlack: Int64 = 120

    /// The lines as messages, after the thread's own.
    func messages(from me: String?) -> [ChatMessage] {
        items.map { ChatMessage(id: $0.id, at: $0.at, from: me ?? "", text: $0.text, outgoing: true) }
    }

    func state(_ id: Int64) -> State? { items.first { $0.id == id }?.state }

    private mutating func set(_ id: Int64, _ state: State) {
        guard let index = items.firstIndex(where: { $0.id == id }) else { return }
        items[index].state = state
    }
}

enum ChatLayout {
    static let groupGap: Int64 = 5 * 60
    static let timeGap: Int64 = 15 * 60

    /// `me` is our Soulseek name; room lines from it count as ours even though they arrive
    /// like anyone else's.
    static func lines(_ messages: [ChatMessage], me: String?) -> [ChatLine] {
        func mine(_ m: ChatMessage) -> Bool {
            m.outgoing || (me.map { m.from.caseInsensitiveCompare($0) == .orderedSame } ?? false)
        }
        func sameGroup(_ a: ChatMessage, _ b: ChatMessage) -> Bool {
            mine(a) == mine(b) && a.from.caseInsensitiveCompare(b.from) == .orderedSame && b.at - a.at < groupGap
        }
        return messages.indices.map { i in
            let m = messages[i]
            let previous = i > 0 ? messages[i - 1] : nil
            let next = i + 1 < messages.count ? messages[i + 1] : nil
            let timeAbove = previous.map { m.at - $0.at >= timeGap } ?? true
            let nextTimeBreak = next.map { $0.at - m.at >= timeGap } ?? true
            return ChatLine(
                message: m, mine: mine(m),
                startsGroup: timeAbove || previous.map { !sameGroup($0, m) } ?? true,
                endsGroup: nextTimeBreak || next.map { !sameGroup(m, $0) } ?? true,
                timeAbove: timeAbove)
        }
    }
}

/// A conversation or a room: bubbles that start at the bottom and stay there as lines arrive,
/// with a glass compose bar that rides the keyboard.
struct ChatThread: View {
    var messages: [ChatMessage]
    var me: String?
    /// Rooms: names over other people's groups, and their avatars beside them.
    var showsSenders = false
    var empty: String
    var placeholder: String
    var canSend: Bool
    /// What fixes a Soulseek that's down, for people who may change it (Open Connections).
    var fix: (() -> Void)? = nil
    var send: @MainActor (String) async throws -> Void
    var openUser: @MainActor (String) -> Void

    @State private var draft = ""
    @State private var outbox = Outbox()
    @FocusState private var focused: Bool

    private var lines: [ChatLine] {
        ChatLayout.lines(messages + outbox.messages(from: me), me: me).map { line in
            var line = line
            line.outgoing = outbox.state(line.id)
            return line
        }
    }

    /// Our lines as the server has them, for `Outbox.settle`.
    private var mine: [ChatMessage] {
        messages.filter { message in
            message.outgoing || (me.map { $0.caseInsensitiveCompare(message.from) == .orderedSame } ?? false)
        }
    }

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 0) {
                    if messages.isEmpty {
                        Text(empty)
                            .font(.plex(.body))
                            .foregroundStyle(.inkSecondary)
                            .multilineTextAlignment(.center)
                            .frame(maxWidth: 280)
                            .padding(.top, Spacing.clearance)
                    }
                    ForEach(lines) { line in
                        row(line)
                    }
                    Color.clear.frame(height: 1).id(Self.bottom)
                }
                .padding(.horizontal, Spacing.s)
                .padding(.bottom, Spacing.xs)
            }
            .defaultScrollAnchor(.bottom)
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: messages.last?.id) {
                withAnimation(.smooth) { proxy.scrollTo(Self.bottom, anchor: .bottom) }
            }
            .onChange(of: outbox.items.count) { before, now in
                guard now > before else { return }
                withAnimation(.smooth) { proxy.scrollTo(Self.bottom, anchor: .bottom) }
            }
            .onChange(of: messages) { outbox.settle(with: mine) }
            .onChange(of: focused) { _, focused in
                guard focused else { return }
                Task {
                    // After the keyboard has moved the bar.
                    try? await Task.sleep(for: .milliseconds(250))
                    withAnimation(.smooth) { proxy.scrollTo(Self.bottom, anchor: .bottom) }
                }
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: Spacing.xs) {
                if !canSend, let fix {
                    Button("Open Connections", action: fix)
                        .rowButton(prominent: true)
                }
                ChatComposer(text: $draft, placeholder: placeholder, enabled: canSend, focused: $focused, send: submit)
            }
        }
        .task {
            if DemoMode.screen == .messageFailed, outbox.items.isEmpty {
                let id = outbox.add("Still have that Burial rip?", at: Int64(Date().timeIntervalSince1970))
                outbox.failed(id, APIError.offline.localizedDescription)
            }
        }
    }

    private static let bottom = "bottom"

    @ViewBuilder
    private func row(_ line: ChatLine) -> some View {
        VStack(spacing: 0) {
            if line.timeAbove {
                Text(ChatClock.separator(line.message.at))
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkTertiary)
                    .frame(maxWidth: .infinity)
                    .padding(.top, Spacing.l)
                    .padding(.bottom, Spacing.xs)
            }
            if showsSenders, !line.mine, line.startsGroup {
                Button { openUser(line.message.from) } label: {
                    Text(line.message.from)
                        .font(.plex(.footnote, weight: .medium))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                }
                .buttonStyle(.plain)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.leading, 36 + Spacing.xs + Spacing.s)
                .padding(.top, line.timeAbove ? 0 : Spacing.s)
                .padding(.bottom, Spacing.hair)
            }
            HStack(alignment: .bottom, spacing: Spacing.xs) {
                if showsSenders, !line.mine {
                    Group {
                        if line.endsGroup {
                            Button { openUser(line.message.from) } label: {
                                PeerAvatar(username: line.message.from, size: 30)
                            }
                            .buttonStyle(.plain)
                        } else {
                            Color.clear
                        }
                    }
                    .frame(width: 30, height: 30)
                    .padding(.leading, Spacing.xxs)
                }
                ChatBubble(line: line, resend: { resend(line.id) }, discard: { outbox.discard(line.id) })
            }
            .padding(.top, line.startsGroup && !line.timeAbove && !(showsSenders && !line.mine) ? Spacing.s : 2)
            if let state = line.outgoing {
                OutgoingStatus(state: state)
            }
        }
    }

    /// The line shows at once and the field clears; the server is asked in the background.
    private func submit() {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, canSend else { return }
        draft = ""
        Haptics.impact()
        let id = withAnimation(.smooth) { outbox.add(text, at: Int64(Date().timeIntervalSince1970)) }
        deliver(text, id)
    }

    private func resend(_ id: Int64) {
        guard canSend, let text = withAnimation(.smooth, { outbox.resend(id) }) else { return }
        deliver(text, id)
    }

    private func deliver(_ text: String, _ id: Int64) {
        Task {
            do {
                try await send(text)
                withAnimation(.smooth) {
                    outbox.sent(id)
                    outbox.settle(with: mine)
                }
            } catch {
                Haptics.error()
                withAnimation(.smooth) { outbox.failed(id, APIError.message(error)) }
            }
        }
    }
}

/// Under a line of ours the server hasn't shown back: Sending, or why it didn't go (Messages'
/// "Not Delivered").
private struct OutgoingStatus: View {
    var state: Outbox.State

    var body: some View {
        Group {
            switch state {
            case .sending:
                Text("Sending").foregroundStyle(.inkTertiary)
            case .failed(let why):
                Text("Not sent. Tap to try again.")
                    .foregroundStyle(.danger)
                    .accessibilityHint(why)
            case .sent:
                EmptyView()
            }
        }
        .font(.plex(.footnote))
        .frame(maxWidth: .infinity, alignment: .trailing)
        .padding(.trailing, Spacing.xs)
        .padding(.top, Spacing.hair)
        .transition(.opacity)
    }
}

/// One line as a bubble: ours on the right in the moon's lilac, theirs on the left. Lines in a
/// group share a flatter corner on the speaker's side, like Messages.
struct ChatBubble: View {
    var line: ChatLine
    /// Sends a failed line of ours again.
    var resend: () -> Void = {}
    /// Takes a failed line of ours away.
    var discard: () -> Void = {}

    private var failed: Bool {
        if case .failed = line.outgoing { return true }
        return false
    }

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.xs) {
            bubble
                .opacity(line.outgoing == .sending ? 0.6 : 1)
            if failed {
                Button(action: resend) {
                    Image(systemName: "exclamationmark.circle.fill")
                        .font(.glyph(.headline))
                        .foregroundStyle(.danger)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Not sent. Try again")
                .transition(.scale.combined(with: .opacity))
            }
        }
        .frame(maxWidth: .infinity, alignment: line.mine ? .trailing : .leading)
        .contentShape(Rectangle())
        .onTapGesture { if failed { resend() } }
    }

    @ViewBuilder
    private var bubble: some View {
        let big: CGFloat = 20
        let small: CGFloat = 6
        let shape = line.mine
            ? UnevenRoundedRectangle(
                topLeadingRadius: big, bottomLeadingRadius: big,
                bottomTrailingRadius: line.endsGroup ? big : small, topTrailingRadius: line.startsGroup ? big : small,
                style: .continuous)
            : UnevenRoundedRectangle(
                topLeadingRadius: line.startsGroup ? big : small, bottomLeadingRadius: line.endsGroup ? big : small,
                bottomTrailingRadius: big, topTrailingRadius: big, style: .continuous)
        Text(line.message.text)
            .font(.plex(.body))
            .foregroundStyle(line.mine ? Color.onBrand : Color.ink)
            .padding(.horizontal, Spacing.m)
            .padding(.vertical, Spacing.xs)
            .background(line.mine ? Color.brand : Color.wash, in: shape)
            .contentShape(.contextMenuPreview, shape)
            .contextMenu {
                if failed {
                    Button(action: resend) { Label("Try again", systemImage: "arrow.clockwise") }
                }
                Button {
                    UIPasteboard.general.string = line.message.text
                } label: {
                    Label("Copy", systemImage: "doc.on.doc")
                }
                if failed {
                    Button(role: .destructive, action: discard) { Label("Delete", systemImage: "trash") }
                } else {
                    Text(ChatClock.separator(line.message.at))
                }
            }
            .frame(maxWidth: 290, alignment: line.mine ? .trailing : .leading)
            .accessibilityElement(children: .combine)
            .accessibilityLabel(line.mine ? "You: \(line.message.text)" : "\(line.message.from): \(line.message.text)")
    }
}

/// The compose bar: a glass field that grows to six lines, and a send button that floats out of
/// it once there's something to send.
struct ChatComposer: View {
    @Binding var text: String
    var placeholder: String
    var enabled: Bool
    var focused: FocusState<Bool>.Binding
    var send: () -> Void

    @Namespace private var glass

    private var hasText: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            GlassEffectContainer(spacing: Spacing.xs) {
                HStack(alignment: .bottom, spacing: Spacing.xs) {
                    TextField(placeholder, text: $text, axis: .vertical)
                        .font(.plex(.body))
                        .lineLimit(1...6)
                        .focused(focused)
                        .disabled(!enabled)
                        .padding(.horizontal, Spacing.m)
                        .padding(.vertical, Spacing.s)
                        .frame(minHeight: 44)
                        .glassEffect(.regular.interactive(), in: RoundedRectangle(cornerRadius: 22, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 22, style: .continuous).strokeBorder(.fieldBorder))
                        .glassEffectID("field", in: glass)
                    if hasText, enabled {
                        Button(action: send) {
                            Image(systemName: "arrow.up")
                                .font(.glyph(.headline, weight: .bold))
                                .frame(width: 30, height: 30)
                        }
                        .buttonStyle(.glassProminent)
                        .buttonBorderShape(.circle)
                        .foregroundStyle(.onBrand)
                        .glassEffectID("send", in: glass)
                        .accessibilityLabel("Send")
                    }
                }
            }
        }
        .animation(.smooth(duration: 0.3), value: hasText)
        .padding(.horizontal, Spacing.s)
        .padding(.top, Spacing.xs)
        .padding(.bottom, Spacing.xs)
    }
}
