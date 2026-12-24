import Foundation

enum SpeedSchedule {
    static func evening(timeZone: String) -> [String: JSONValue] {
        [
            "start_minute": .int(18 * 60), "end_minute": .int(23 * 60),
            "upload_limit_kib": .int(256), "download_limit_kib": .null,
            "time_zone": .string(timeZone),
        ]
    }

    /// Minutes after midnight as a time today, in `zone`.
    static func date(minute: Int, in zone: TimeZone, now: Date = Date()) -> Date {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        let midnight = calendar.startOfDay(for: now)
        return calendar.date(byAdding: .minute, value: minute, to: midnight) ?? midnight
    }

    /// A time's minutes after midnight, in `zone`.
    static func minute(of date: Date, in zone: TimeZone) -> Int {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        let parts = calendar.dateComponents([.hour, .minute], from: date)
        return (parts.hour ?? 0) * 60 + (parts.minute ?? 0)
    }
}
