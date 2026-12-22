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
    var id: Int64 { message.id }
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
    var send: @MainActor (String) async throws -> Void
    var openUser: @MainActor (String) -> Void

    @State private var draft = ""
    @State private var sending = false
    @State private var problem: String?
    @FocusState private var focused: Bool

    private var lines: [ChatLine] { ChatLayout.lines(messages, me: me) }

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
            ChatComposer(
                text: $draft, placeholder: placeholder, enabled: canSend, sending: sending, problem: problem,
                focused: $focused, send: submit)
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
                ChatBubble(line: line)
            }
            .padding(.top, line.startsGroup && !line.timeAbove && !(showsSenders && !line.mine) ? Spacing.s : 2)
        }
    }

    private func submit() {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, canSend, !sending else { return }
        sending = true
        problem = nil
        Task {
            do {
                try await send(text)
                draft = ""
                Haptics.impact()
            } catch {
                problem = APIError.message(error)
                Haptics.error()
            }
            sending = false
        }
    }
}

/// One line as a bubble: ours on the right in the moon's lilac, theirs on the left. Lines in a
/// group share a flatter corner on the speaker's side, like Messages.
struct ChatBubble: View {
    var line: ChatLine

    var body: some View {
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
                Button {
                    UIPasteboard.general.string = line.message.text
                } label: {
                    Label("Copy", systemImage: "doc.on.doc")
                }
                Text(ChatClock.separator(line.message.at))
            }
            .frame(maxWidth: 290, alignment: line.mine ? .trailing : .leading)
            .frame(maxWidth: .infinity, alignment: line.mine ? .trailing : .leading)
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
    var sending: Bool
    var problem: String?
    var focused: FocusState<Bool>.Binding
    var send: () -> Void

    @Namespace private var glass

    private var hasText: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.xs) {
            if let problem {
                Text(problem)
                    .font(.plex(.footnote))
                    .foregroundStyle(.danger)
                    .padding(.horizontal, Spacing.xs)
                    .transition(.opacity)
            }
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
                            Group {
                                if sending {
                                    InlineSpinner(tint: .onBrand)
                                } else {
                                    Image(systemName: "arrow.up")
                                        .font(.glyph(.headline, weight: .bold))
                                }
                            }
                            .frame(width: 30, height: 30)
                        }
                        .buttonStyle(.glassProminent)
                        .buttonBorderShape(.circle)
                        .foregroundStyle(.onBrand)
                        .disabled(sending)
                        .glassEffectID("send", in: glass)
                        .accessibilityLabel("Send")
                    }
                }
            }
        }
        .animation(.smooth(duration: 0.3), value: hasText)
        .animation(.smooth, value: problem)
        .padding(.horizontal, Spacing.s)
        .padding(.top, Spacing.xs)
        .padding(.bottom, Spacing.xs)
    }
}
