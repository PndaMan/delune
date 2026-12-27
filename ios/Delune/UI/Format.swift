import Foundation
#if canImport(SwiftUI)
    import SwiftUI
#endif

enum Format {
    /// "0.3.0 (564744c)"
    static func version(_ version: String, commit: String?) -> String {
        commit.map { "\(version) (\($0.prefix(7)))" } ?? version
    }

    static func bytes(_ value: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: value, countStyle: .file)
    }

    static func speed(_ bytesPerSecond: Double) -> String {
        guard bytesPerSecond >= 1 else { return "" }
        return ByteCountFormatter.string(fromByteCount: Int64(bytesPerSecond), countStyle: .file) + "/s"
    }

    static func trackTime(_ seconds: Double?) -> String {
        guard let seconds, seconds > 0 else { return "" }
        let total = Int(seconds.rounded())
        return String(format: "%d:%02d", total / 60, total % 60)
    }

    static func runtime(_ seconds: Double) -> String {
        let minutes = Int((seconds / 60).rounded())
        return minutes >= 60 ? "\(minutes / 60) hr \(minutes % 60) min" : "\(minutes) min"
    }

    static func plural(_ count: Int, _ one: String, _ many: String? = nil) -> String {
        "\(count) \(count == 1 ? one : (many ?? one + "s"))"
    }

    static func relative(_ unix: Int64) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unix))
        if Date().timeIntervalSince(date) < 60 { return "Just now" }
        return date.formatted(.relative(presentation: .named))
    }

    /// "1997 - OK Computer [FLAC 24-96]" → "OK Computer": a Soulseek folder's album, without the
    /// year in front or the tags behind.
    static func albumName(_ folderTitle: String) -> String {
        var name = folderTitle
        while let tag = name.range(of: #"\s*[\[\(\{][^\]\)\}]*[\]\)\}]\s*$"#, options: .regularExpression), tag.lowerBound > name.startIndex {
            name.removeSubrange(tag)
        }
        if let year = name.range(of: #"^\s*(19|20)\d{2}\s*[-–.]\s*"#, options: .regularExpression), year.upperBound < name.endIndex {
            name.removeSubrange(year)
        }
        name = name.trimmingCharacters(in: .whitespaces)
        return name.isEmpty ? folderTitle : name
    }

    /// "03 - Song Title.flac" → "Song Title". Folder names rarely need more than this.
    /// A full Soulseek path ("@@music\\Artist\\Album\\03 - Song.flac") counts by its last part.
    static func trackTitle(_ fileName: String) -> String {
        let leaf = fileName.split(whereSeparator: { $0 == "\\" || $0 == "/" }).last.map(String.init) ?? fileName
        var name = (leaf as NSString).deletingPathExtension
        // "Artist - Album - 03 - Title": what follows the part that's only a number.
        let parts = name.components(separatedBy: " - ")
        if let number = parts.dropLast().firstIndex(where: { part in
            let digits = part.trimmingCharacters(in: .whitespaces)
            return (1...3).contains(digits.count) && digits.allSatisfy(\.isASCII) && digits.allSatisfy(\.isNumber)
        }) {
            return parts[(number + 1)...].joined(separator: " - ").trimmingCharacters(in: .whitespaces)
        }
        // Leading "01 ", "01. ", "1-03 - ", "A1 "...
        if let range = name.range(of: #"^\s*([A-Da-d]?\d{1,3}([-.]\d{1,3})?)\s*[-._)]?\s*"#, options: .regularExpression),
           range.upperBound < name.endIndex
        {
            name = String(name[range.upperBound...])
        }
        return name.trimmingCharacters(in: .whitespaces)
    }
}

extension Candidate {
    /// "FLAC 24/96", "MP3 320": the server's label when it sends one.
    var qualityText: String {
        if let qualityLabel { return qualityLabel }
        guard let quality else { return "Unknown quality" }
        return quality.codec.rawValue.uppercased()
    }
}

extension Format {
    /// "3 h ago", "2 days ago".
    static func ago(_ unix: Int64) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unix))
        if Date().timeIntervalSince(date) < 60 { return "Just now" }
        return date.formatted(.relative(presentation: .numeric, unitsStyle: .abbreviated))
    }
}

extension QualityTier {
    /// The tier a share folder's label suggests: hi-res for 24-bit or high rates, lossless for
    /// FLAC/ALAC/WAV/AIFF/APE/WV, lossy otherwise, unknown without one.
    init(label: String?) {
        guard let label, !label.isEmpty else { self = .unknown; return }
        let upper = label.uppercased()
        if upper.contains("24/") || upper.range(of: #"/(88|96|176|192)"#, options: .regularExpression) != nil {
            self = .hiRes
        } else if ["FLAC", "ALAC", "WAV", "AIFF", "APE", "WV"].contains(where: { upper.hasPrefix($0) }) {
            self = .lossless
        } else {
            self = .lossy
        }
    }
}
