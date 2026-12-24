import Foundation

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

enum ChatClock {
    /// "14:02" today, "Tue 14:02" within six days, else "3 Sep". Like the web's chat.
    static func short(_ unix: Int64, now: Date = Date(), calendar: Calendar = .current) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unix))
        let time = date.formatted(.dateTime.hour().minute())
        if calendar.isDate(date, inSameDayAs: now) { return time }
        if now.timeIntervalSince(date) < 6 * 86_400 { return "\(date.formatted(.dateTime.weekday(.abbreviated))) \(time)" }
        return date.formatted(.dateTime.day().month(.abbreviated))
    }

    /// Between messages in a thread: "Today 14:02", "Yesterday 09:10", "Tue 14:02", "3 Sep 14:02".
    static func separator(_ unix: Int64, now: Date = Date(), calendar: Calendar = .current) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unix))
        let time = date.formatted(.dateTime.hour().minute())
        if calendar.isDate(date, inSameDayAs: now) { return "Today \(time)" }
        if calendar.isDateInYesterday(date) { return "Yesterday \(time)" }
        if now.timeIntervalSince(date) < 6 * 86_400 { return "\(date.formatted(.dateTime.weekday(.abbreviated))) \(time)" }
        return "\(date.formatted(.dateTime.day().month(.abbreviated))) \(time)"
    }
}
