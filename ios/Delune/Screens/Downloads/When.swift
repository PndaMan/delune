import Foundation

extension String {
    /// "maya" → "Maya": people by their first name.
    var firstName: String {
        guard let first = first else { return self }
        return first.uppercased() + dropFirst()
    }

    /// "Track 3 of 10" after a comma: "Radiohead, track 3 of 10".
    var lowercasedFirst: String { prefix(1).lowercased() + dropFirst() }
}

enum When {
    /// "just now", "5 min ago", "3 h ago", else "12 Dec" (web: notifications and health).
    static func short(_ unix: Int64, now: Date = Date()) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unix))
        let seconds = now.timeIntervalSince(date)
        if seconds < 60 { return "just now" }
        if seconds < 3600 { return "\(Int(seconds / 60)) min ago" }
        if seconds < 86_400 { return "\(Int(seconds / 3600)) h ago" }
        return date.formatted(.dateTime.day().month(.abbreviated))
    }

    /// "Today", "Yesterday", "Monday" within a week, else "12 December".
    static func day(_ unix: Int64, now: Date = Date(), calendar: Calendar = .current) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unix))
        if calendar.isDate(date, inSameDayAs: now) { return "Today" }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) {
            return "Yesterday"
        }
        if let week = calendar.date(byAdding: .day, value: -6, to: calendar.startOfDay(for: now)), date >= week {
            return date.formatted(.dateTime.weekday(.wide))
        }
        return date.formatted(.dateTime.day().month(.wide))
    }

    /// The start of that day, for grouping.
    static func dayKey(_ unix: Int64, calendar: Calendar = .current) -> Date {
        calendar.startOfDay(for: Date(timeIntervalSince1970: TimeInterval(unix)))
    }
}
