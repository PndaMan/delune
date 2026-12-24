import Foundation

enum SearchFormat {
    /// "35 min", "1 h 04 min".
    static func length(_ seconds: Double?) -> String {
        guard let seconds, seconds > 0 else { return "None" }
        let minutes = Int((seconds / 60).rounded())
        return minutes >= 60 ? String(format: "%d h %02d min", minutes / 60, minutes % 60) : "\(minutes) min"
    }

    /// "1.2 MB/s", or nil when unknown.
    static func speed(_ bytesPerSecond: Double) -> String? {
        bytesPerSecond >= 1 ? Format.speed(bytesPerSecond) : nil
    }

    /// "24 bit, 96 kHz", "320 kbps".
    static func quality(_ quality: Quality?) -> String {
        guard let quality else { return "Quality not reported" }
        if quality.codec.isLossless {
            guard let bits = quality.bitDepth, let rate = quality.sampleRate else { return "Lossless" }
            let khz = Double(rate) / 1000
            let rateText = khz.rounded() == khz ? String(Int(khz)) : String(format: "%.1f", khz)
            return "\(bits) bit, \(rateText) kHz"
        }
        guard let kbps = quality.bitrateKbps else { return "Bitrate not reported" }
        return quality.vbr ? "\(kbps) kbps, variable" : "\(kbps) kbps"
    }

    /// "Out tomorrow", "Out in 4 days", "Yesterday", "3 Mar".
    static func releaseDay(_ iso: String, now: Date = Date()) -> String {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        guard let date = formatter.date(from: iso) else { return iso }
        let calendar = Calendar.current
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: date)).day ?? 0
        let short = date.formatted(.dateTime.day().month(.abbreviated))
        switch days {
        case 1: return "Out tomorrow"
        case 2..<14: return "Out in \(days) days"
        case 14...: return "Out \(short)"
        case 0: return "Out today"
        case -1: return "Yesterday"
        case -6 ... -2: return "\(-days) days ago"
        default:
            let sameYear = calendar.component(.year, from: date) == calendar.component(.year, from: now)
            return sameYear ? short : date.formatted(.dateTime.day().month(.abbreviated).year())
        }
    }

    /// Days from today to a `YYYY-MM-DD` date (negative in the past).
    static func daysUntil(_ iso: String, now: Date = Date()) -> Int {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        guard let date = formatter.date(from: iso) else { return 0 }
        let calendar = Calendar.current
        return calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: date)).day ?? 0
    }

    /// "Album", "EP", "Single".
    static func kind(_ kind: String) -> String {
        switch kind.lowercased() {
        case "ep": "EP"
        case "single": "Single"
        default: "Album"
        }
    }

    /// "52 hours", "12 days", "40 minutes".
    static func listening(_ seconds: Int64) -> String {
        let hours = Double(seconds) / 3600
        if hours >= 72 { return Format.plural(Int((hours / 24).rounded()), "day") }
        if hours >= 1 { return Format.plural(Int(hours.rounded()), "hour") }
        return Format.plural(Int((Double(seconds) / 60).rounded()), "minute")
    }

    static func count(_ n: Int) -> String { n.formatted(.number) }

    /// "just now", "12 min ago", "3 h ago", "3 Mar".
    static func ago(_ unix: Int64, now: Date = Date()) -> String {
        let seconds = now.timeIntervalSince1970 - Double(unix)
        if seconds < 60 { return "just now" }
        if seconds < 3600 { return "\(Int(seconds / 60)) min ago" }
        if seconds < 86_400 { return "\(Int(seconds / 3600)) h ago" }
        return Date(timeIntervalSince1970: Double(unix)).formatted(.dateTime.day().month(.abbreviated))
    }
}

/// The library in one number for Search's home.
enum LibraryFacts {
    /// "1,284 albums", or nil for an empty library.
    static func headline(_ stats: LibraryStats) -> String? {
        guard stats.songs > 0 else { return nil }
        return "\(SearchFormat.count(stats.albums)) \(stats.albums == 1 ? "album" : "albums")"
    }

    /// "2026-12", the way the server names months.
    static func month(_ date: Date) -> String {
        let parts = Calendar(identifier: .gregorian).dateComponents([.year, .month], from: date)
        return String(format: "%04d-%02d", parts.year ?? 0, parts.month ?? 0)
    }
}

/// Music services by name (web: providerName).
enum ProviderName {
    static func of(_ provider: String) -> String {
        switch provider.lowercased() {
        case "soulseek": "Soulseek"
        case "qobuz": "Qobuz"
        case "tidal": "Tidal"
        case "deezer": "Deezer"
        case "youtube-music", "youtube": "YouTube Music"
        case "soundcloud", "sound-cloud": "SoundCloud"
        case "bandcamp": "Bandcamp"
        case "spotify": "Spotify"
        case "apple-music", "apple": "Apple Music"
        case "musicbrainz": "MusicBrainz"
        default: provider.capitalized
        }
    }
}
