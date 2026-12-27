import Foundation
import Observation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// What the library already holds of an album, against a copy about to be downloaded.
enum LibraryCopy {
    /// Whether a copy of `chosen` quality would only repeat the library's: its copy is the same
    /// tier or better (lossy < lossless < hi-res). Unknown quality on either side is no upgrade.
    static func isRepeat(library: Quality?, chosen: QualityTier) -> Bool {
        guard let library else { return true }
        return chosen == .unknown || QualityTier(library) >= chosen
    }

    static func isRepeat(library: Quality?, chosen: Quality?) -> Bool {
        isRepeat(library: library, chosen: QualityTier(chosen))
    }

    /// Whether downloading `files` of `candidate` needs a confirm first: the library has every one
    /// of them, at the same quality or better.
    static func needsConfirm(_ holding: LibraryHolding?, candidate: Candidate, files: [CandidateFile]) -> Bool {
        guard let holding, holding.owned, !files.isEmpty else { return false }
        return missing(files, in: holding).isEmpty && isRepeat(library: holding.quality, chosen: candidate.quality)
    }

    /// The audio files the library doesn't have yet (all of them when the album isn't there).
    /// Each library song stands for one file: an album with "Intro" once doesn't own both discs'
    /// intros. Same rules as the web's `ownership` (fixtures/matching/tracks.json).
    static func missing(_ audio: [CandidateFile], in holding: LibraryHolding?) -> [CandidateFile] {
        guard let holding, holding.owned else { return audio }
        var owned: [String: Int] = [:]
        for track in holding.tracks {
            let key = libraryKey(track.title, artists: [holding.artist])
            if !key.isEmpty { owned[key, default: 0] += 1 }
        }
        let context = [holding.artist, holding.album]
        return audio.filter { file in
            // Best guess first: "01 - Other Guy - Title" is "Title" when there's no "Other Guy - Title".
            for guess in fileTitles(file.name, context: context) {
                let key = songKey(guess)
                if let left = owned[key], left > 0 {
                    owned[key] = left - 1
                    return false
                }
            }
            return true
        }
    }

    /// Bracketed words that are notes, not part of the song's name: "(feat. …)", "[2011 Remaster]".
    private static let note =
        #"^\s*(feat|ft\b|featuring|with\b|prod\b|from\b|taken from\b)|remaster|explicit|clean|bonus|album version|mono|stereo"#
    /// A dash tail that only labels the recording: "- 2011 Remaster", "- Remastered", "- From …".
    private static let dashLabel =
        #"^\s*((\d{4}\s+)?(\d{2}[\s-]?bit\s+)?(digital(ly)?\s+)?(remaster(ed)?|explicit|clean|mono|stereo|bonus track|album version)(\s+(version|\d{4}))?|(taken\s+)?from\s+\S.*)\s*$"#

    private static func isNote(_ inner: String) -> Bool {
        inner.range(of: note, options: [.regularExpression, .caseInsensitive]) != nil || isQuality(inner)
    }

    /// A dash tail that's only labels: "2011 Remaster [24-96]", "[FLAC]", "24 Bit Remaster".
    private static func isDashLabel(_ part: String) -> Bool {
        var bare = ""
        var dropped = false
        var rest = Substring(part)
        while let open = rest.firstIndex(where: { $0 == "(" || $0 == "[" }) {
            bare += rest[..<open]
            let close: Character = rest[open] == "(" ? ")" : "]"
            let inside = rest[rest.index(after: open)...]
            guard let end = inside.firstIndex(of: close) else {
                bare.append(rest[open])
                rest = inside
                continue
            }
            if isNote(String(inside[..<end])) {
                bare += " "
                dropped = true
            } else {
                bare += rest[open...end]
            }
            rest = inside[inside.index(after: end)...]
        }
        bare += rest
        if bare.trimmingCharacters(in: .whitespaces).isEmpty { return dropped }
        return bare.range(of: dashLabel, options: [.regularExpression, .caseInsensitive]) != nil || isQuality(bare)
    }

    private static let formats: Set<String> = ["flac", "mp3", "alac", "aac", "wav", "ogg", "opus", "m4a", "aiff", "dsd", "mqa"]
    private static let qualityWords: Set<String> = ["hq", "hires", "lossless", "web", "cd", "vinyl", "v0", "v2"]

    /// "96", "320", "44.1": a rate or a depth.
    private static func isRate(_ word: String?) -> Bool {
        word?.range(of: #"^\d{2,3}(\.\d)?$"#, options: .regularExpression) != nil
    }

    /// Runs of digits ("44.1" too) and of letters: "24bit" is "24", "bit".
    private static func runs(_ word: String) -> [String] {
        let chars = Array(word)
        var out: [String] = []
        var i = 0
        while i < chars.count {
            let start = i
            if chars[i].isASCII, chars[i].isNumber {
                while i < chars.count, chars[i].isASCII, chars[i].isNumber { i += 1 }
                if i + 1 < chars.count, chars[i] == ".", chars[i + 1].isASCII, chars[i + 1].isNumber {
                    i += 1
                    while i < chars.count, chars[i].isASCII, chars[i].isNumber { i += 1 }
                }
            } else if chars[i].isLetter {
                while i < chars.count, chars[i].isLetter { i += 1 }
            } else {
                i += 1
                continue
            }
            out.append(String(chars[start..<i]))
        }
        return out
    }

    /// A tag that only says how the file was made: "24-96", "24bit-96kHz", "FLAC", "320kbps", "HQ",
    /// "Hi-Res", a year. Read word by word, as the web's `isQuality` and the server's read it.
    nonisolated static func isQuality(_ text: String) -> Bool {
        let lowered = text.lowercased().replacingOccurrences(of: "hi-res", with: "hires").replacingOccurrences(of: "hi res", with: "hires")
        var words: [String] = []
        for word in lowered.split(whereSeparator: { $0.isWhitespace || "-/_,".contains($0) }).map(String.init) {
            if formats.contains(word) || qualityWords.contains(word) { words.append(word) } else { words += runs(word) }
        }
        if words.isEmpty { return false }
        let at = { (i: Int) in i < words.count ? words[i] : nil }
        let isYear = { (w: String) in w.count == 4 && w.allSatisfy { $0.isASCII && $0.isNumber } }
        var i = 0
        var afterFormat = false
        while i < words.count {
            let a = words[i]
            let format = formats.contains(a)
            if isYear(a) || qualityWords.contains(a) || format {
                i += 1
            } else if isRate(a), at(i + 1) == "kbps" || at(i + 1) == "khz" {
                i += 2
            } else if isRate(a), at(i + 1) == "bit" {
                i += isRate(at(i + 2)) ? (at(i + 3) == "khz" ? 4 : 3) : 2
            } else if isRate(a), isRate(at(i + 1)) {
                i += at(i + 2) == "khz" ? 3 : 2
            } else if isRate(a), afterFormat {
                // "MP3 320".
                i += 1
            } else {
                return false
            }
            afterFormat = format
        }
        return true
    }

    /// The key of a library song's title. A tag-less library can name a song "Velvet Harbor - Glass
    /// Hours": the artist (`artists`) before the dash isn't part of the title.
    nonisolated static func libraryKey(_ title: String, artists: [String?]) -> String {
        let parts = dashParts(title)
        if parts.count > 1, !isDashLabel(parts[1]),
           artists.contains(where: { $0.map { !$0.isEmpty && songKey($0) == songKey(parts[0]) } ?? false })
        {
            return songKey(parts.dropFirst().joined(separator: " - "))
        }
        return songKey(title)
    }

    /// Split on a dash that's a word of its own, as "Artist - Title" names are. En and em dashes too.
    private static func dashParts(_ text: String) -> [String] {
        let words = text.split(whereSeparator: \.isWhitespace).map(String.init)
        return words.split(omittingEmptySubsequences: false, whereSeparator: { ["-", "\u{2013}", "\u{2014}"].contains($0) })
            .map { $0.joined(separator: " ") }
    }

    /// A bracketed number reads as a plain one: "(01) Title" and "[01] Title" are "01 Title". Beside
    /// spaces, an underscore is a separator, and so is a dash straight after the number.
    private static func tidyStem(_ stem: Substring) -> String {
        var stem = stem.trimmingCharacters(in: .whitespaces)
        // Beside spaces, an underscore is a separator: "01 Velvet Harbor_Glass Hours".
        if stem.contains(" ") {
            stem = stem.split(separator: "_", omittingEmptySubsequences: false)
                .map { $0.trimmingCharacters(in: .whitespaces) }.joined(separator: " - ")
        }
        // "01–Glass Hours": a dash straight after the number.
        if let found = stem.range(of: #"^\d{1,3}\s*[\u2013\u2014]\s*"#, options: .regularExpression) {
            let digits = stem[found].filter { $0.isASCII && $0.isNumber }
            return "\(digits) - \(stem[found.upperBound...])"
        }
        for pattern in [#"^\((\d{1,3})\)\s*"#, #"^\[(\d{1,3})\]\s*"#] {
            if let found = stem.range(of: pattern, options: .regularExpression) {
                let digits = stem[found].filter { $0.isASCII && $0.isNumber }
                return "\(digits) \(stem[found.upperBound...])"
            }
        }
        return stem
    }

    /// A dash segment that names a version ("Live", "Radio Edit"): another recording, never an artist.
    private static let versionWords: Set<String> = [
        "live", "remix", "mix", "edit", "acoustic", "instrumental", "demo", "reprise", "version", "session",
        "unplugged", "rework", "dub", "extended", "karaoke", "cappella", "stripped", "cover",
    ]

    private static func isVersion(_ part: String) -> Bool {
        part.split(whereSeparator: { !($0.isLetter || $0.isNumber) }).contains { versionWords.contains($0.lowercased()) }
    }

    /// Every title a shared file name could hold, best guess (`fileTitle`) first, as the web's
    /// `fileTitles`. After a track number, any one dash segment, first or last, may be an artist:
    /// "01 - Other Guy - Title" on a compilation, "01 Title - Velvet Harbor". A segment that names a
    /// version ("- Live") never is, and the album or its artist (`context`) is never the title. The
    /// whole name is a guess too, for titles that start with a number ("99 Lanterns").
    nonisolated static func fileTitles(_ fileName: String, context: [String?] = []) -> [String] {
        let primary = fileTitle(fileName, context: context)
        let leaf = fileName.split(whereSeparator: { $0 == "\\" || $0 == "/" }).last.map(String.init) ?? fileName
        guard let dot = leaf.lastIndex(of: "."), dot > leaf.startIndex,
              audioExtensions.contains(leaf[leaf.index(after: dot)...].lowercased())
        else { return [primary] }
        let stem = tidyStem(leaf[..<dot]).replacingOccurrences(of: "_", with: " ").trimmingCharacters(in: .whitespaces)
        var titles = [primary, stem]
        let parts = dashParts(stem)
        let isNumber = { (part: String) in (1...3).contains(part.count) && part.allSatisfy { $0.isASCII && $0.isNumber } }
        var rest: [String]?
        if let number = parts.firstIndex(where: isNumber), number < parts.count - 1 {
            rest = Array(parts[(number + 1)...])
        } else if let title = afterPosition(stem) {
            rest = dashParts(title)
        }
        if let rest, !rest.isEmpty {
            titles.append(rest.joined(separator: " - "))
            if rest.count > 1 {
                titles.append(rest.dropFirst().joined(separator: " - "))
                // "03 - Glass Hours - Glass Hours Again": what's left is the album's name, not the
                // title, unless what's dropped is a name the context knows ("03 Glass Hours - Velvet Harbor").
                let known = { (part: String) in context.contains { $0.map { !$0.isEmpty && songKey($0) == songKey(part) } ?? false } }
                let before = rest.dropLast().joined(separator: " - ")
                let tail = rest[rest.count - 1]
                if !isVersion(tail), !known(before) || known(tail) { titles.append(before) }
            }
        }
        var seen = Set<String>()
        return titles.filter { !$0.isEmpty && seen.insert($0).inserted }
    }

    /// The title after a leading "A1 ", "03. " or "2-04 ".
    private static func afterPosition(_ stem: String) -> String? {
        for position in [#"^[A-H]\d{1,2}[\s.\-)]+"#, #"^(\d[-.])?\d{1,3}[\s.\-)]+"#] {
            if let found = stem.range(of: position, options: .regularExpression), found.upperBound < stem.endIndex {
                return String(stem[found.upperBound...])
            }
        }
        return nil
    }

    /// A comparison key for song titles, the web's `titleKey`: case, accents, full-width letters,
    /// punctuation and notes don't count, "&" reads as "and"; a version ("(Remix)") stays. Only the
    /// same key is the same song: "Night" isn't "Nightmare". Marks of other scripts stay with their
    /// letter: "が" isn't "か".
    nonisolated static func songKey(_ title: String) -> String {
        let decomposed = title.decomposedStringWithCompatibilityMapping.unicodeScalars
            .filter { !(0x300...0x36F).contains($0.value) }
        let folded = String(String.UnicodeScalarView(decomposed)).precomposedStringWithCanonicalMapping.lowercased()
        // Bracket groups: dropped when they're a note, else kept as words.
        var kept = ""
        var rest = Substring(folded)
        while let open = rest.firstIndex(where: { $0 == "(" || $0 == "[" }) {
            kept += rest[..<open]
            let close: Character = rest[open] == "(" ? ")" : "]"
            let inside = rest[rest.index(after: open)...]
            guard let end = inside.firstIndex(of: close) else {
                kept.append(rest[open])
                rest = inside
                continue
            }
            let inner = String(inside[..<end])
            if !isNote(inner) { kept += " \(inner) " }
            rest = inside[inside.index(after: end)...]
        }
        kept += rest
        var parts = dashParts(kept)
        if parts.count > 1 { parts = [parts[0]] + parts.dropFirst().filter { !isDashLabel($0) } }
        var text = parts.joined(separator: " ")
        if let feat = text.range(of: #"\s(feat\.?|ft\.|featuring)\s.*$"#, options: .regularExpression) {
            text.removeSubrange(feat)
        }
        text = text.replacingOccurrences(of: "&", with: "and").replacingOccurrences(of: "colour", with: "color")
        return String(text.filter { $0.isLetter || $0.isNumber })
    }

    private static let audioExtensions: Set<String> =
        ["flac", "alac", "wav", "aif", "aiff", "mp3", "m4a", "aac", "opus", "ogg", "oga", "wv", "ape", "dsf", "dff"]

    /// The song title in a shared file name, read as the web's `parseTrackName` reads it:
    /// "Artist - Album - 03 - Time.flac", "03. Time.flac", "2-04 Time.flac", "A1 Time.flac" and
    /// "01-artist-time.flac" are all "Time". `context` names the album and its artist: "03 - Artist -
    /// Time.flac" is then "Time" too. A file that isn't audio keeps its whole name.
    nonisolated static func fileTitle(_ fileName: String, context: [String?] = []) -> String {
        let leaf = fileName.split(whereSeparator: { $0 == "\\" || $0 == "/" }).last.map(String.init) ?? fileName
        guard let dot = leaf.lastIndex(of: "."), dot > leaf.startIndex,
              audioExtensions.contains(leaf[leaf.index(after: dot)...].lowercased())
        else { return leaf }
        let raw = tidyStem(leaf[..<dot])

        // Scene releases: "01-artist-title_words.flac".
        if !raw.contains(" "), raw.range(of: #"^\d{1,3}-[^-]"#, options: .regularExpression) != nil,
           let dash = raw.firstIndex(of: "-")
        {
            let parts = raw[raw.index(after: dash)...].split(separator: "-")
                .map { $0.replacingOccurrences(of: "_", with: " ").trimmingCharacters(in: .whitespaces) }
                .filter { !$0.isEmpty }
            let title = parts.count > 1 ? parts.dropFirst().joined(separator: " - ") : (parts.first ?? "")
            if !title.isEmpty { return title }
        }

        let stem = raw.replacingOccurrences(of: "_", with: " ").trimmingCharacters(in: .whitespaces)
        var parts = dashParts(stem)
        let isNumber = { (part: String) in (1...3).contains(part.count) && part.allSatisfy { $0.isASCII && $0.isNumber } }
        if let number = parts.firstIndex(where: isNumber), number < parts.count - 1 {
            let known = Set(context.compactMap { $0 }.map(songKey).filter { !$0.isEmpty })
            var rest = Array(parts[(number + 1)...])
            while rest.count > 1, known.contains(songKey(rest[0])), !isDashLabel(rest[1]) { rest.removeFirst() }
            return rest.joined(separator: " - ")
        }
        if let title = afterPosition(stem) { return title }
        while parts.count > 1, let last = parts.last, isDashLabel(last) { parts.removeLast() }
        return parts.last ?? stem
    }

    /// A folder's cover state from what the library holds: every track, some, or the album with
    /// none of its songs named alike (files named "Track 01", say), which is still the album.
    static func state(_ holding: LibraryHolding?, audio: [CandidateFile]) -> CoverState? {
        guard let holding, holding.owned else { return nil }
        let missing = missing(audio, in: holding).count
        return missing > 0 && missing < audio.count ? .partial : .inLibrary
    }

    /// The library's album a copy repeats, to open in place of the copy (Apple Music opens your
    /// copy of what you have). Nil when the copy would add something.
    static func libraryAlbum(_ holding: LibraryHolding?, audio: [CandidateFile]) -> AlbumHit? {
        guard state(holding, audio: audio) == .inLibrary, let holding, let album = holding.album, let artist = holding.artist
        else { return nil }
        return AlbumHit(title: album, artist: artist, year: holding.year, cover: nil)
    }

    /// The toast's words, e.g. "In your library as FLAC 24/96".
    static func fact(_ holding: LibraryHolding?) -> String? {
        guard let holding, holding.owned else { return nil }
        return holding.qualityLabel.map { "In your library as \($0)" } ?? "In your library"
    }
}

/// A download that would only repeat the library's copy, held back until "Get again".
struct RepeatDownload: Identifiable {
    let id = UUID()
    let album: String
    let fact: String?
    let start: () -> Void

    /// What the toast says.
    var message: String { fact ?? "In your library" }
}

#if canImport(SwiftUI)
extension View {
    /// A repeat download asks nothing: a toast says what the library has, with "Get again" to go
    /// ahead (Apple Music and Spotify don't ask before a download; simplicity audit S19). The
    /// binding clears as soon as the toast is up, so the caller can ask again.
    func repeatDownloadConfirm(_ ask: Binding<RepeatDownload?>) -> some View {
        onChange(of: ask.wrappedValue?.id, initial: true) { _, id in
            guard id != nil, let item = ask.wrappedValue else { return }
            ask.wrappedValue = nil
            Toasts.shared.show(item.message, action: (title: "Get again", run: item.start))
        }
    }
}
#endif

/// What the library holds of the albums on screen: asked once a minute per album, like the web's
/// per-row query, and readable at once so a row's tap and marks follow the last answer.
@MainActor @Observable
final class LibraryHoldings {
    @OnePerLaunch static var shared = LibraryHoldings()
    private(set) var found: [String: LibraryHolding] = [:]
    @ObservationIgnored private var asked: [String: Date] = [:]

    nonisolated static func key(artist: String?, album: String, context: String?) -> String {
        "\(artist ?? "")|\(album)|\(context ?? "")"
    }

    func known(artist: String?, album: String, context: String?) -> LibraryHolding? {
        found[Self.key(artist: artist, album: album, context: context)]
    }

    func lookup(artist: String?, album: String, context: String?, fetch: () async -> LibraryHolding?) async -> LibraryHolding? {
        let key = Self.key(artist: artist, album: album, context: context)
        if let hit = found[key], let at = asked[key], at.timeIntervalSinceNow > -60 { return hit }
        guard let result = await fetch() else { return found[key] }
        asked[key] = Date()
        if found[key] != result { found[key] = result }
        return result
    }
}

extension AppModel {
    /// What the library holds of a Soulseek folder or catalogue album, cached for the session.
    func holding(artist: String?, album: String, context: String?) async -> LibraryHolding? {
        await LibraryHoldings.shared.lookup(artist: artist, album: album, context: context) {
            try? await self.api { try await $0.libraryAlbum(artist: artist, album: album, context: context) }
        }
    }

    /// The last answer for an album, without asking.
    func knownHolding(artist: String?, album: String, context: String?) -> LibraryHolding? {
        LibraryHoldings.shared.known(artist: artist, album: album, context: context)
    }
}
