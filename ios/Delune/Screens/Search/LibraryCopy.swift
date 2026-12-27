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
        let context = [holding.artist, holding.album]
        // A scene group is the field every file ends in: "01-velvet_harbor-glass_hours-grp".
        let group = sceneGroup(audio.map(\.name))
        let names = audio.map { file in group.map { withoutGroup(file.name, group: $0) } ?? file.name }
        // The closest match wins, whichever file comes first: every exact match is made before any
        // tolerant one, so "01 Rain" can't take the "Harbor Rain" that "05 Harbor Rain" is.
        // Exact keys first, read once per file and per song; the tolerant match only runs on what's left.
        let artists = Array(context.prefix(1))
        let keys = names.map { Set(fileTitles($0, context: context).map(songKey).filter { !$0.isEmpty }) }
        let songKeys = holding.tracks.map { libraryKey($0.title, artists: artists) }
        var tiers = Array(repeating: [Int?](repeating: nil, count: holding.tracks.count), count: audio.count)
        func tierOf(_ f: Int, _ i: Int) -> Int {
            if let known = tiers[f][i] { return known }
            let found = fileMatch(names[f], library: holding.tracks[i].title, context: context)
            tiers[f][i] = found
            return found
        }
        var used = Array(repeating: false, count: holding.tracks.count)
        var held = Array(repeating: false, count: audio.count)
        for tier in 1...3 {
            for f in audio.indices where !held[f] {
                let at = holding.tracks.indices.first { i in
                    !used[i] && (tier == 1 ? (!songKeys[i].isEmpty && keys[f].contains(songKeys[i])) : tierOf(f, i) == tier)
                }
                if let at {
                    used[at] = true
                    held[f] = true
                }
            }
        }
        return audio.indices.filter { !held[$0] }.map { audio[$0] }
    }

    /// A dash tail that only labels the recording: "- 2011 Remaster", "- Remastered", "- Mono".
    private static let dashLabel =
        #"^\s*((\d{4}\s+)?(\d{2}[\s-]?bit\s+)?(digital(ly)?\s+)?(remaster(ed)?|explicit|clean|mono|stereo|single|bonus track|album version)(\s+(version|\d{4}))?)\s*$"#

    /// Words that name a group, so a credit with one is another recording: "(feat. the Kestrel Trio)".
    private static let group: Set<String> = [
        "trio", "quartet", "quintet", "sextet", "septet", "octet", "combo", "orchestra", "orchestre", "orquesta",
        "orkest", "orch", "philharmonic", "philharmonia", "sinfonia", "symphony", "symphonic", "choir", "chorus",
        "singers", "band", "ensemble", "horns", "brass", "strings", "live", "unplugged", "session",
    ]

    /// A credit that names no version and no group: "feat. Bo Rix".
    private static func plainCredit(_ text: String) -> Bool {
        !namesVersion(text) && !alnumWords(text.lowercased()).contains { group.contains($0) }
    }

    /// What a "From …" may name and still be the same recording: a release, or a quoted title.
    private static let sourceKinds: Set<String> =
        ["film", "movie", "motion", "picture", "soundtrack", "ost", "series", "show", "game", "musical", "album", "ep"]

    /// "From \"Paper Ships\"", "From the Motion Picture Soundtrack". "From the Concert" is another recording.
    private static func sourceNote(_ text: String) -> Bool {
        let quoted = text.contains { "\"\u{201C}\u{201D}\u{AB}\u{BB}\u{2018}\u{2019}".contains($0) } || text.filter { $0 == "'" }.count >= 2
        return (quoted || alnumWords(text.lowercased()).contains { sourceKinds.contains($0) }) && plainCredit(text)
    }

    /// Letters that make a catalogue-like token a version ("RMX-1234") or a work number ("BWV1007").
    private static let notCatalogue = ["rmx", "mix", "edit", "demo", "remix", "live", "take", "dub", "version", "ver", "rev", "v"]
    private static let workNumbers: Set<String> = ["bwv", "op", "k", "kv", "hob", "d", "rv", "hwv", "s", "woo"]

    /// A catalogue number: one token of letters that name no version, then digits ("ABC-1234", "SRCS1234").
    private static func isCatalogue(_ text: String) -> Bool {
        let token = text.trimmingCharacters(in: .whitespaces).lowercased()
        guard token.range(of: #"^[a-z]{2,6}[-_]*[0-9]{2,6}$"#, options: .regularExpression) != nil else { return false }
        let letters = String(token.prefix(while: { $0.isASCII && $0.isLetter }))
        return !versionNames.contains(letters) && !notCatalogue.contains { letters.contains($0) } && !workNumbers.contains(letters)
    }

    /// Words that only tag a recording, on their own.
    private static let tagWords: Set<String> = [
        "e", "explicit", "clean", "dirty", "uncensored", "mastered", "digital", "digitally", "mono", "stereo",
        "official", "audio", "video", "lyric", "lyrics", "visualizer", "visualiser", "bonus", "hidden", "album",
        "vinyl", "sacd", "deluxe", "single", "hq", "hd",
    ]
    /// Words that tag a recording only after one of these: "Album Version", "Bonus Track", "Official
    /// Music Video", "Remastered In 2011". "(Bonus Version)" and "(Original Version)" are versions.
    private static let tagAfter: [String: Set<String>] = [
        "version": ["album", "explicit", "clean", "remastered"],
        "track": ["bonus", "hidden"],
        "rip": ["vinyl"],
        "for": ["mastered"],
        "itunes": ["for"],
        "edition": ["deluxe", "remastered"],
        "in": ["remastered"],
        "music": ["official"],
        "4k": ["official"],
    ]
    /// Two words that tag a recording only together.
    private static let tagPairs: Set<String> = ["original mix", "lp version", "music video", "expanded edition"]

    /// Whether every word only tags a recording: tag words, and the rest a quality tag or a year
    /// ("2011 Remaster"). A remaster in any language ("Remasterizado") counts. "(Bonus Version)" doesn't.
    private static func onlyTags(_ words: [String]) -> Bool {
        if words.isEmpty { return false }
        var rest: [String] = []
        var prev: String?
        var i = 0
        while i < words.count {
            let w = words[i]
            if i + 1 < words.count, tagPairs.contains("\(w) \(words[i + 1])") {
                prev = words[i + 1]
                i += 2
                continue
            }
            let after = prev.map { tagAfter[w]?.contains($0) ?? false } ?? false
            if w.hasPrefix("remast") || w.hasPrefix("rimast") {
                prev = "remastered"
            } else if tagWords.contains(w) || after {
                prev = w
            } else {
                rest.append(w)
            }
            i += 1
        }
        return rest.isEmpty || isQuality(rest.joined(separator: " "))
    }

    /// Whether a bracket is only a note on the recording, by an allowlist: who's on it ("feat. Bo
    /// Rix", "Produced by Bo Rix") unless that names a version or a group, or the release it's from; how the file was made; a
    /// catalogue number; or only tag words ("2011 Remaster", "Official Audio", "Original Mix"). Any
    /// other word is another recording: "(Reimagined)", "(Monologue)". The server's `is_note`.
    private static func isNote(_ inner: String) -> Bool {
        let lowered = inner.lowercased()
        if isQuality(lowered) || isCatalogue(lowered) { return true }
        // "With" is a credit like "feat.": "(with Bo Rix)" drops, "(with the Bo Rix Trio)" doesn't.
        if lowered.range(of: #"^\s*(feat|featuring|ft|with|prod|produced)(?![a-z0-9_])"#, options: .regularExpression) != nil {
            return plainCredit(lowered)
        }
        if lowered.range(of: #"^\s*(from|taken from)(?![a-z0-9_])"#, options: .regularExpression) != nil {
            return sourceNote(lowered)
        }
        return onlyTags(alnumWords(lowered))
    }

    /// Words that name another recording or song, even beside a note word: "(Mono Remix)".
    private static let versionNames: Set<String> = [
        "remix", "mix", "edit", "live", "acoustic", "instrumental", "demo", "rework", "vip", "dub", "extended",
        "again", "pt", "part", "reprise", "interlude", "intro", "outro", "session", "sessions", "unplugged", "sped",
        "slowed", "orchestral", "karaoke", "cappella", "acapella", "stripped", "cover", "piano", "reverb", "nightcore",
        "recorded", "rerecorded", "8d", "take", "takes", "outtake", "alternate", "alt", "rehearsal", "skit",
    ]

    private static func namesVersion(_ text: String) -> Bool {
        alnumWords(text.lowercased()).contains { versionNames.contains($0) }
    }

    /// Whether a bracket drops out of a title (`isNote`).
    private static func drops(_ inner: String) -> Bool {
        isNote(inner)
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
            if drops(String(inside[..<end])) {
                bare += " "
                dropped = true
            } else {
                bare += rest[open...end]
            }
            rest = inside[inside.index(after: end)...]
        }
        bare += rest
        if bare.trimmingCharacters(in: .whitespaces).isEmpty { return dropped }
        if isQuality(bare) { return true }
        // Where it's from, but not "From the Concert".
        if bare.range(of: #"^\s*(taken\s+)?from\s+\S"#, options: [.regularExpression, .caseInsensitive]) != nil { return sourceNote(bare) }
        // The same tags as in brackets: "- Remastered Edition", "- Official Music Video".
        if isCatalogue(bare) || onlyTags(alnumWords(bare.lowercased())) { return true }
        return bare.range(of: dashLabel, options: [.regularExpression, .caseInsensitive]) != nil
    }

    private static let formats: Set<String> = ["flac", "mp3", "alac", "aac", "wav", "ogg", "opus", "m4a", "aiff", "dsd", "mqa"]
    private static let qualityWords: Set<String> = ["hq", "hires", "lossless", "web", "cd", "vinyl", "v0"]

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
        var title = title
        // "With" the album's artist is no other recording: "Glass Hours (with Velvet Harbor)".
        let trimmed = title.trimmingCharacters(in: .whitespaces)
        if let last = trimmed.last, last == ")" || last == "]", let open = trimmed.lastIndex(where: { $0 == "(" || $0 == "[" }) {
            let words = alnumWords(fold(String(trimmed[trimmed.index(after: open)..<trimmed.index(before: trimmed.endIndex)])))
            let named = artists.compactMap { $0 }.map { alnumWords(fold($0).replacingOccurrences(of: "&", with: " and ")) }.filter { !$0.isEmpty }
            if words.first == "with", named.contains(Array(words.dropFirst())) { title = String(trimmed[..<open]) }
        }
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
        "acapella", "sped", "slowed", "reverb", "orchestral", "piano", "nightcore", "sessions", "interlude", "vip",
        "pt", "part", "intro", "outro", "again", "8d", "take", "takes", "outtake", "alternate", "alt", "rehearsal", "skit",
    ]
    /// Roman numerals a title's part may end in: "Glass Hours II".
    private static let roman: Set<String> = ["ii", "iii", "iv", "vi", "vii", "viii", "ix", "xi", "xii"]

    private static func isVersion(_ part: String) -> Bool {
        roman.contains(part.trimmingCharacters(in: .whitespaces).lowercased())
            || part.split(whereSeparator: { !($0.isLetter || $0.isNumber) }).contains { versionWords.contains($0.lowercased()) }
    }

    /// A trailing dash segment that isn't part of the title: a featured artist, a label ("2011
    /// Remaster") or only tags ("Official Audio").
    private static func tailDrops(_ part: String) -> Bool {
        let lowered = part.trimmingCharacters(in: .whitespaces).lowercased()
        let first = lowered.split(separator: " ", omittingEmptySubsequences: false).first.map {
            String($0.prefix(while: { $0.isLetter || $0.isNumber }))
        } ?? ""
        return (["feat", "ft", "featuring"].contains(first) && plainCredit(lowered)) || isDashLabel(part) || isQuality(lowered) || onlyTags(alnumWords(lowered))
    }

    /// The group every scene-named file in a folder ends in: "grp" for "01-velvet_harbor-glass_hours-grp"
    /// beside "02-velvet_harbor-sundial-grp". Only when two or more files are scene-named and all end in
    /// the same field, which names no version: one file's last field is its title's.
    nonisolated static func sceneGroup(_ files: [String]) -> String? {
        var group: String?
        var count = 0
        for file in files {
            guard let dot = file.lastIndex(of: "."), dot > file.startIndex,
                  audioExtensions.contains(file[file.index(after: dot)...].lowercased()),
                  let parts = sceneParts(tidyStem(file[..<dot]))
            else { continue }
            guard parts.count >= 3, let last = parts.last?.lowercased() else { return nil }
            if let group, group != last { return nil }
            group = last
            count += 1
        }
        guard let group, count >= 2, !isVersion(group) else { return nil }
        return group
    }

    /// A file's name without its folder's scene group: "01-velvet_harbor-glass_hours.flac".
    nonisolated static func withoutGroup(_ fileName: String, group: String) -> String {
        guard let dot = fileName.lastIndex(of: "."), let dash = fileName[..<dot].lastIndex(of: "-") else { return fileName }
        let field = fileName[fileName.index(after: dash)..<dot].replacingOccurrences(of: "_", with: " ")
            .trimmingCharacters(in: .whitespaces).lowercased()
        guard field == group, let parts = sceneParts(tidyStem(fileName[..<dot])), parts.count >= 3 else { return fileName }
        return String(fileName[..<dash]) + String(fileName[dot...])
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
                // The last segment goes only when it's the artist the context knows ("03 Glass Hours -
                // Velvet Harbor"), a featured artist or tags: "07 Glass Hours - Part 2" and "01 Love -
                // Song" keep it. "03 - Glass Hours - Official Audio" isn't the album "Glass Hours".
                let known = { (part: String) in context.contains { $0.map { !$0.isEmpty && songKey($0) == songKey(part) } ?? false } }
                let before = rest.dropLast().joined(separator: " - ")
                let tail = rest[rest.count - 1]
                if known(tail) || (tailDrops(tail) && !known(before)) { titles.append(before) }
            }
        }
        // A scene title's own tail goes the same way: "ひかり - 24-bit remaster".
        let own = dashParts(titles[0])
        if own.count > 1, tailDrops(own[own.count - 1]) {
            let before = own.dropLast().joined(separator: " - ")
            if !context.contains(where: { $0.map { !$0.isEmpty && songKey($0) == songKey(before) } ?? false }) { titles.append(before) }
        }
        var seen = Set<String>()
        return titles.filter { !$0.isEmpty && seen.insert($0).inserted }
    }

    /// A scene release's name after its number: "01-velvet_harbor-glass_hours-grp" is "velvet
    /// harbor", "glass hours", "grp".
    private static func sceneParts(_ raw: String) -> [String]? {
        guard !raw.contains(" "), raw.range(of: #"^\d{1,3}-[^-]"#, options: .regularExpression) != nil,
              let dash = raw.firstIndex(of: "-")
        else { return nil }
        // A spaced dash is the title's own: "ひかり_-_24-bit_remaster" is "ひかり - 24-bit remaster".
        let after = raw[raw.index(after: dash)...]
        let cut = after.range(of: "_-_")
        let fields = cut.map { after[..<$0.lowerBound] } ?? after
        let tail = cut.map { after[$0.upperBound...].replacingOccurrences(of: "_", with: " ").trimmingCharacters(in: .whitespaces) } ?? ""
        var parts = fields.split(separator: "-")
            .map { $0.replacingOccurrences(of: "_", with: " ").trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
        if !tail.isEmpty, !parts.isEmpty { parts[parts.count - 1] += " - \(tail)" }
        return parts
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
    /// Case, full width and Latin accents out; marks of other scripts stay with their letter, so
    /// "й" isn't "и" and "が" isn't "か". A final sigma is a sigma.
    nonisolated static func fold(_ title: String) -> String {
        var kept = String.UnicodeScalarView()
        var latin = false
        for scalar in title.decomposedStringWithCompatibilityMapping.unicodeScalars {
            if (0x300...0x36F).contains(scalar.value) {
                if !latin { kept.append(scalar) }
                continue
            }
            let v = scalar.value
            latin = (0x41...0x5A).contains(v) || (0x61...0x7A).contains(v) || (0xC0...0x24F).contains(v) || (0x1E00...0x1EFF).contains(v)
            kept.append(scalar)
        }
        return String(kept).precomposedStringWithCanonicalMapping.lowercased().replacingOccurrences(of: "ς", with: "σ")
    }

    // MARK: The loose match: main's, less its reviewed mistakes
    //
    // Ownership is the exact key, or the same once tag brackets are out, or main's tolerant match
    // (a title inside the other, so a tag nobody listed, "[E]" or "(Official Audio)", doesn't lose
    // a song) less the false positives reviewed in fixtures/matching: a title inside a word
    // ("Night" in "Nightmare"), and an extra word that names another song ("Again", "Pt. 2",
    // "Live"). The server (song_match.rs) and the web (track-name.ts) do the same.

    private static let looseNote = #"^\s*(feat|ft\b|featuring|with\b|prod\b)|remaster|explicit|clean|bonus|album version|mono|stereo"#
    private static let looseVersion = ["remix", "mix", "edit", "version", "live", "acoustic", "instrumental", "demo", "rework", "vip", "dub", "extended"]
    private static let distinct: Set<String> = ["again", "pt", "part", "reprise", "interlude", "remix", "live", "acoustic", "demo", "instrumental"]
    private static let keeps: Set<String> = [
        "mix", "edit", "version", "rework", "vip", "dub", "extended", "session", "sessions", "unplugged",
        "sped", "slowed", "orchestral", "karaoke", "cappella", "acapella", "stripped", "cover", "piano", "reverb", "nightcore",
        "intro", "outro", "recorded", "rerecorded", "8d", "take", "takes", "outtake", "alternate", "alt", "rehearsal", "skit",
    ]
    /// Words that name another song, not another recording: the loose match and the keys see to them.
    private static let songWords: Set<String> = ["again", "pt", "part"]

    /// The words that name another recording, in brackets or dash tails that aren't only tags:
    /// "Lanterns (MTV Unplugged)" has "unplugged", "Lanterns - Live" has "live", "Lanterns [E]"
    /// and "Live (Official Audio)" have none. Two titles that differ in these are other recordings.
    nonisolated static func recordingMarks(_ title: String, artists: [String?]) -> [String] {
        var marks = Set<String>()
        // In a bracket every word counts; in a dash tail, which may be the title's own, version words.
        let add = { (text: String, every: Bool) in
            for w in alnumWords(text.lowercased()) where every || ((distinct.contains(w) || keeps.contains(w)) && !songWords.contains(w)) {
                marks.insert(w)
            }
        }
        let named = artists.compactMap { $0 }.map { alnumWords(fold($0).replacingOccurrences(of: "&", with: " and ")) }.filter { !$0.isEmpty }
        var outside = ""
        var rest = Substring(title)
        while let open = rest.firstIndex(where: { $0 == "(" || $0 == "[" || $0 == "{" }) {
            outside += rest[..<open]
            let close: Character = rest[open] == "(" ? ")" : rest[open] == "[" ? "]" : "}"
            let inside = rest[rest.index(after: open)...]
            guard let end = inside.firstIndex(of: close) else {
                outside.append(rest[open])
                rest = inside
                continue
            }
            let inner = String(inside[..<end])
            // Nor is a bracket naming the artist or a number: "Glass Hours (Velvet Harbor)", "(01)".
            if !decoration(inner, artists: named) { add(inner, true) }
            outside += " "
            rest = inside[inside.index(after: end)...]
        }
        outside += rest
        var parts = dashParts(outside)
        // A dash the name starts with splits nothing off: "– Sped Up" is one part.
        if parts.first?.isEmpty == true { parts.removeFirst() }
        // A leading artist isn't a tail: "Velvet Harbor - Live Wire" has none.
        if parts.count > 1, artists.contains(where: { $0.map { !$0.isEmpty && songKey($0) == songKey(parts[0]) } ?? false }) {
            parts.removeFirst()
        }
        for part in parts.dropFirst() where !isDashLabel(part) { add(part, false) }
        return marks.sorted()
    }

    private static func alnumWords(_ text: String) -> [String] {
        text.split(whereSeparator: { !($0.isLetter || $0.isNumber) }).map { partWord(String($0)) }
    }

    /// "Pt" is "part": "Tide, Pt. 2" is "Tide, Part 2".
    private static func partWord(_ word: String) -> String {
        word.lowercased() == "pt" ? "part" : word
    }

    /// main's title key, as words: case, Latin accents, punctuation and bracketed notes don't count.
    nonisolated static func looseWords(_ title: String) -> [String] {
        let lowered = fold(title).replacingOccurrences(of: "'", with: "").replacingOccurrences(of: "\u{2019}", with: "")
        var kept = ""
        var rest = Substring(lowered)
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
            if inner.range(of: looseNote, options: [.regularExpression, .caseInsensitive]) == nil || !drops(inner) {
                kept += " \(inner) "
            }
            rest = inside[inside.index(after: end)...]
        }
        kept += rest
        return alnumWords(kept.replacingOccurrences(of: "&", with: "and").replacingOccurrences(of: "colour", with: "color"))
    }

    /// Whether two titles are the same song by main's tolerant rule, less its reviewed mistakes.
    /// With `longerA`, only `a` may be the longer title.
    nonisolated static func looseSame(_ a: String, _ b: String, longerA: Bool = false, artists: [String?] = []) -> Bool {
        let (wa, wb) = (looseWords(a), looseWords(b))
        let (ka, kb) = (wa.joined(), wb.joined())
        if ka.isEmpty || kb.isEmpty { return false }
        if ka == kb { return true }
        if longerA, ka.utf8.count < kb.utf8.count { return false }
        let (words, long, short) = ka.utf8.count >= kb.utf8.count ? (wa, ka, kb) : (wb, kb, ka)
        let named = artists.compactMap { $0 }.map { alnumWords(fold($0).replacingOccurrences(of: "&", with: " and ")) }.filter { !$0.isEmpty }
        let longFirst = ka.utf8.count >= kb.utf8.count
        guard onlyDecorated(longFirst ? a : b, longFirst ? b : a, artists: named) else { return false }
        // main's rule.
        guard short.count >= 4, let first = long.range(of: short) else { return false }
        var left = long
        left.removeSubrange(first)
        if looseVersion.contains(where: { left.contains($0) }) { return false }
        // Less its mistakes: the shorter title must be whole words of the longer, and what's
        // left must not name another song. Offsets in UTF-8 bytes.
        let bytes = Array(long.utf8), needle = Array(short.utf8)
        var starts: [Int] = []
        var at = 0
        for w in words {
            starts.append(at)
            at += w.utf8.count
        }
        let edges = Set(starts + [at])
        guard needle.count <= bytes.count else { return false }
        for i in 0...(bytes.count - needle.count) where Array(bytes[i..<(i + needle.count)]) == needle {
            let end = i + needle.count
            guard edges.contains(i), edges.contains(end) else { continue }
            let rest = zip(words, starts).filter { $0.1 < i || $0.1 >= end }.map(\.0)
            if !rest.contains(where: { distinct.contains($0) }) { return true }
        }
        return false
    }

    /// Letters before a number that name a version or a part: "V2", "Rev2", "Mk2", "No2", "Pt2".
    private static let significant: Set<String> = ["v", "ver", "rev", "mk", "no", "act", "pt", "part", "vol", "op"]

    /// A word that only numbers or files a song: "01", "Track01", "D1". "Pt2" is a part, "D960" a work.
    private static func filing(_ word: String) -> Bool {
        let letters = String(word.prefix(while: { $0.isASCII && $0.isLetter })).lowercased()
        let digits = word.count - letters.count
        if versionNames.contains(letters) || significant.contains(letters)
            || notCatalogue.contains(where: { $0.count > 1 && letters.contains($0) })
            || (workNumbers.contains(letters) && letters != "d") || (letters == "d" && digits > 2)
        {
            return false
        }
        if word.range(of: #"^0[0-9]+$"#, options: .regularExpression) != nil { return true }
        return word.range(of: #"^[a-zA-Z]{1,5}[0-9]{1,3}$"#, options: .regularExpression) != nil
    }

    /// A bracket that only decorates a title: a note, the artist (also "with" them) or a number ("(01)").
    private static func decoration(_ inner: String, artists: [[String]]) -> Bool {
        let words = alnumWords(inner.lowercased())
        let withArtist = words.first == "with" && artists.contains(Array(words.dropFirst()))
        return drops(inner) || artists.contains(words) || withArtist || (!words.isEmpty && words.allSatisfy { filing($0) })
    }

    /// A title's words once its decorations are out: brackets that only decorate, dash labels, a
    /// featured artist ("ft Bo Rix").
    private static func coreWords(_ title: String, artists: [[String]]) -> [String] {
        let lowered = fold(title).replacingOccurrences(of: "'", with: "").replacingOccurrences(of: "\u{2019}", with: "")
        var kept = ""
        var rest = Substring(lowered)
        while let open = rest.firstIndex(where: { $0 == "(" || $0 == "[" || $0 == "{" }) {
            kept += rest[..<open]
            let close: Character = rest[open] == "(" ? ")" : rest[open] == "[" ? "]" : "}"
            let inside = rest[rest.index(after: open)...]
            guard let end = inside.firstIndex(of: close) else {
                kept.append(rest[open])
                rest = inside
                continue
            }
            let inner = String(inside[..<end])
            kept += decoration(inner, artists: artists) ? " " : " \(inner) "
            rest = inside[inside.index(after: end)...]
        }
        kept += rest
        var parts = dashParts(kept)
        while parts.count > 1, let last = parts.last, isDashLabel(last) { parts.removeLast() }
        let words = alnumWords(parts.joined(separator: " ").replacingOccurrences(of: "&", with: " and ").replacingOccurrences(of: "colour", with: "color"))
        var core = words
        if let cut = words.indices.dropFirst().first(where: { ["ft", "feat", "featuring"].contains(words[$0]) }),
           plainCredit(words[cut...].joined(separator: " "))
        {
            core = Array(words[..<cut])
        }
        // A trailing "2011 Remaster" without a dash or brackets.
        let n = core.count
        if n > 2, core[n - 2].count == 4, core[n - 2].allSatisfy({ $0.isASCII && $0.isNumber }), ["remaster", "remastered"].contains(core[n - 1]) {
            core.removeLast(2)
        }
        return core
    }

    /// Whether the longer title only decorates the shorter: every word beyond the shorter's is a
    /// decoration. "Love Song" isn't "Love"; "Glass Hours (Official Audio)" and "Track01 Glass Hours"
    /// are "Glass Hours". One whole dash segment, first or last, may be an artist.
    private static func onlyDecorated(_ long: String, _ short: String, artists: [[String]]) -> Bool {
        let parts = dashParts(long)
        var longs = [long]
        if parts.count > 1 {
            if !isVersion(parts[0]) { longs.append(parts.dropFirst().joined(separator: " - ")) }
        }
        return longs.contains { decorates($0, short, artists: artists) }
    }

    private static func decorates(_ long: String, _ short: String, artists: [[String]]) -> Bool {
        let (lw, sw) = (coreWords(long, artists: artists), coreWords(short, artists: artists))
        let key = sw.joined()
        if key.isEmpty { return false }
        // What's left either side: numbers, or the artist.
        let aside = { (words: ArraySlice<String>) -> Bool in
            let left = words.filter { !filing($0) }
            return left.isEmpty || artists.contains(Array(left))
        }
        for i in lw.indices {
            var joined = ""
            var end = i
            while end < lw.count, joined.utf8.count < key.utf8.count {
                joined += lw[end]
                end += 1
            }
            if joined == key, aside(lw[..<i]), aside(lw[end...]) { return true }
        }
        return false
    }

    /// A title with every bracket ("()", "[]", "{}") that doesn't name a version taken out:
    /// "Glass Hours {Explicit}" and "Glass Hours [E]" are both "Glass Hours". "(Live)" and
    /// "(Part II)" stay, and so does a bracket with only a number ("(2)").
    nonisolated static func bareTitle(_ title: String) -> String {
        var out = ""
        var rest = Substring(title)
        while let open = rest.firstIndex(where: { $0 == "(" || $0 == "[" || $0 == "{" }) {
            out += rest[..<open]
            let close: Character = rest[open] == "(" ? ")" : rest[open] == "[" ? "]" : "}"
            let inside = rest[rest.index(after: open)...]
            guard let end = inside.firstIndex(of: close) else {
                out.append(rest[open])
                rest = inside
                continue
            }
            if isNote(String(inside[..<end])) {
                out += " "
            } else {
                out += rest[open...end]
            }
            rest = inside[inside.index(after: end)...]
        }
        out += rest
        return out
    }

    /// The spellings of a title the loose match tries: as it is, without a leading artist or
    /// trailing labels ("- 2011 Remaster", "- Single"), and either one bare.
    private static func looseForms(_ title: String, artists: [String?]) -> [String] {
        var parts = dashParts(title)
        if parts.count > 1, artists.contains(where: { $0.map { !$0.isEmpty && songKey($0) == songKey(parts[0]) } ?? false }) {
            parts.removeFirst()
        }
        while parts.count > 1, let last = parts.last, isDashLabel(last) { parts.removeLast() }
        var core = parts.joined(separator: " - ")
        // A trailing "2011 Remaster" without a dash or brackets.
        if let tail = core.range(of: #"\s+[0-9]{4}\s+remaster(ed)?\s*$"#, options: [.regularExpression, .caseInsensitive]),
           !core[..<tail.lowerBound].trimmingCharacters(in: .whitespaces).isEmpty
        {
            core = String(core[..<tail.lowerBound])
        }
        var forms: [String] = []
        for form in [title, core, bareTitle(title), bareTitle(core)] where !forms.contains(form) { forms.append(form) }
        return forms
    }

    /// main's reading of a file name (the web's frozen `parseTrackName`).
    nonisolated static func looseTitle(_ fileName: String) -> String {
        let leaf = fileName.split(whereSeparator: { $0 == "\\" || $0 == "/" }).last.map(String.init) ?? fileName
        guard let dot = leaf.lastIndex(of: "."), dot > leaf.startIndex,
              audioExtensions.contains(leaf[leaf.index(after: dot)...].lowercased())
        else { return leaf }
        let raw = leaf[..<dot].trimmingCharacters(in: .whitespaces)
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
        let words = stem.split(whereSeparator: \.isWhitespace).map(String.init)
        let parts = words.split(separator: "-", omittingEmptySubsequences: false).map { $0.joined(separator: " ") }
        let isNumber = { (part: String) in (1...3).contains(part.count) && part.allSatisfy { $0.isASCII && $0.isNumber } }
        if let number = parts.firstIndex(where: isNumber), number < parts.count - 1 {
            return parts[(number + 1)...].joined(separator: " - ")
        }
        if let title = afterPosition(stem) {
            return String(title.drop(while: { $0 == "-" || $0 == "." || $0.isWhitespace }))
        }
        return parts.last ?? stem
    }

    /// How a title is a library song: 1 by the exact key, 2 the same once tag brackets are out
    /// ("{Explicit}" is "[E]"), 3 by main's tolerant match less its reviewed mistakes, 0 not.
    nonisolated static func songMatch(_ title: String, library: String, artists: [String?], tiers: Set<Int> = [1, 2, 3]) -> Int {
        let key = songKey(title)
        if tiers.contains(1), !key.isEmpty, key == libraryKey(library, artists: artists) { return 1 }
        // Past the exact key, two titles that name other recordings never match: "Lanterns [E]"
        // isn't "Lanterns (Sped Up)".
        if recordingMarks(title, artists: artists) != recordingMarks(library, artists: artists) { return 0 }
        let bare = songKey(bareTitle(title))
        if tiers.contains(2), !bare.isEmpty, bare == libraryKey(bareTitle(library), artists: artists) { return 2 }
        guard tiers.contains(3) else { return 0 }
        // main's own match on the titles as they are; on their tidier forms, only the title read
        // from the file may have extra words (an artist, a tag), never the library's.
        if looseSame(title, library, artists: artists) { return 3 }
        let mine = looseForms(title, artists: artists)
        return looseForms(library, artists: artists).contains { l in mine.contains { looseSame($0, l, longerA: true, artists: artists) } } ? 3 : 0
    }

    /// How a file is a library song, as `songMatch`: its guesses (`fileTitles`) by the exact and
    /// bare keys, else main's reading and the whole name by the tolerant match. The guesses are
    /// pieces of the name, too loose for a tolerant match. `context`: the album's artist, then title.
    nonisolated static func fileMatch(_ fileName: String, library: String, context: [String?]) -> Int {
        let artists = Array(context.prefix(1))
        let best = fileTitles(fileName, context: context).map { songMatch($0, library: library, artists: artists, tiers: [1, 2]) }
            .filter { $0 > 0 }.min()
        if let best { return best }
        let leaf = fileName.split(whereSeparator: { $0 == "\\" || $0 == "/" }).last.map(String.init) ?? fileName
        // A file that isn't audio is only its name: "Glass Hours.jpg" is no song.
        guard let dot = leaf.lastIndex(of: "."), dot > leaf.startIndex,
              audioExtensions.contains(leaf[leaf.index(after: dot)...].lowercased())
        else { return 0 }
        // The whole name, less the album and artist it starts with: "Velvet Harbor - Glass Hours -
        // 01 - Sundial" isn't the song "Glass Hours".
        var parts = dashParts(String(leaf[..<dot]).replacingOccurrences(of: "_", with: " ").trimmingCharacters(in: .whitespaces))
        while parts.count > 1, context.contains(where: { $0.map { !$0.isEmpty && songKey($0) == songKey(parts[0]) } ?? false }) {
            parts.removeFirst()
        }
        let stem = parts.joined(separator: " - ")
        return [looseTitle(fileName), stem].contains { songMatch($0, library: library, artists: artists, tiers: [3]) == 3 } ? 3 : 0
    }

    nonisolated static func songKey(_ title: String) -> String {
        let folded = fold(title)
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
            if !drops(inner) { kept += " \(inner) " }
            rest = inside[inside.index(after: end)...]
        }
        kept += rest
        var parts = dashParts(kept)
        if parts.count > 1 { parts = [parts[0]] + parts.dropFirst().filter { !isDashLabel($0) } }
        var text = parts.joined(separator: " ")
        // A trailing "2011 Remaster" without a dash or brackets.
        if let year = text.range(of: #"^(.*\S)\s+[0-9]{4}\s+remaster(ed)?\s*$"#, options: .regularExpression) {
            text = text[year].replacingOccurrences(of: #"\s+[0-9]{4}\s+remaster(ed)?\s*$"#, with: "", options: .regularExpression)
        }
        if let feat = text.range(of: #"\s(feat\.?|ft\.|featuring)\s.*$"#, options: .regularExpression), plainCredit(String(text[feat])) {
            text.removeSubrange(feat)
        }
        text = text.replacingOccurrences(of: "&", with: "and").replacingOccurrences(of: "colour", with: "color")
        return alnumWords(text).joined()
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
        if let parts = sceneParts(raw) {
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
