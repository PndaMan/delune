import Foundation

/// A release day in a word or two: "Today", "Yesterday", "Tuesday", "12 Dec"; "Friday" or
/// "3 Jan" ahead.
enum WidgetDay {
    static func label(_ day: Date, now: Date, calendar: Calendar = .current) -> String {
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: day)).day ?? 0
        func style(_ calendar: Calendar) -> Date.FormatStyle {
            Date.FormatStyle(locale: calendar.locale ?? .current, calendar: calendar, timeZone: calendar.timeZone)
        }
        switch days {
        case 0: return "Today"
        case -1: return "Yesterday"
        case 1: return "Tomorrow"
        case -6 ... -2, 2...6: return day.formatted(style(calendar).weekday(.wide))
        default: return day.formatted(style(calendar).day().month(.abbreviated))
        }
    }
}
