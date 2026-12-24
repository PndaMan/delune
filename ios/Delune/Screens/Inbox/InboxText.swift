import Foundation
#if canImport(SwiftUI)
    import SwiftUI
#endif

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

    #if canImport(SwiftUI)
    static func tint(_ kind: String) -> Color {
        switch kind {
        case "download-failed", "request-declined", "server-problem": .danger
        case "imported", "request-approved", "free-flac": .statusGood
        case "pick-a-copy": .warning
        default: .inkSecondary
        }
    }
    #endif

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
