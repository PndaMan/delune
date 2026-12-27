import Foundation

/// Why something didn't work, in plain words: one short line, the person first ("anna is offline",
/// "SpotiFLAC couldn't find it"), instead of the server's or the transfer's own sentence
/// ("Gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall").
/// A plain line the server sends itself always wins. Text that would only say what the screen
/// already shows ("5 copies didn't work out", "It's already downloading") says nothing.
enum PlainReason {
    /// One reason, split so rows can group by it ("anna, bob: offline").
    struct Said: Equatable, Sendable {
        /// Who it's about: a Soulseek user or the downloader. Nil when it's about nobody.
        var who: String?
        /// Why, without the name ("offline", "couldn't find it").
        var why: String
        /// The whole line ("anna is offline").
        var line: String
    }

    /// The line for `raw`, or nil when there's nothing worth saying. `plain` is the server's own
    /// plain line, when it sends one; `downloader` names the outside downloader for its misses;
    /// `who` is the username the text is about, to keep its case.
    static func line(_ raw: String?, plain: String? = nil, downloader: String? = nil, who: String? = nil) -> String? {
        said(raw, plain: plain, downloader: downloader, who: who)?.line
    }

    static func said(_ raw: String?, plain: String? = nil, downloader: String? = nil, who hint: String? = nil) -> Said? {
        if let plain = clean(plain) {
            return Said(who: nil, why: plain, line: capitalised(plain))
        }
        guard var text = clean(raw) else { return nil }
        // "Gave up after 5 tries: …": the tries are noise, the last reason is the news.
        if let rest = match(text, #"^gave up after \d+ tries?: (.+)$"#)?[0] { text = rest }
        if text.hasSuffix(".") { text.removeLast() }

        func person(_ name: String, _ why: String, _ line: String? = nil) -> Said {
            let name = hint.flatMap { $0.caseInsensitiveCompare(name) == .orderedSame ? $0 : nil } ?? name
            return Said(who: name, why: why, line: line.map { name + $0 } ?? "\(name) \(why)")
        }
        func thing(_ line: String) -> Said { Said(who: nil, why: line.lowercasedFirst, line: line) }
        func missed(_ name: String?, said lastLine: String?) -> Said {
            let name = downloader ?? name ?? "The downloader"
            guard let lastLine = clean(lastLine), !isNotFound(lastLine) else {
                return person(name, "couldn't find it")
            }
            // A timing or progress line says nothing about why.
            guard saysWhy(lastLine) else { return person(name, "didn't get anything") }
            let why = firstLine(lastLine).trimmingCharacters(in: CharacterSet(charactersIn: ". "))
            return person(name, "failed", " failed: \(why)")
        }

        // Soulseek transfers (delune-soulseek: connection.rs, transfer.rs, upload.rs).
        if let m = match(text, #"^couldn't connect to (.+?)(?:; they may be offline or behind a firewall| to send the file)?$"#) {
            return person(m[0], "offline", " is offline")
        }
        if let m = match(text, #"^(.+?) didn't answer in time$"#) { return person(m[0], "didn't answer") }
        if let m = match(text, #"^(.+?) accepted but never started sending$"#) { return person(m[0], "never started sending") }
        if let m = match(text, #"^the transfer from (.+?) dropped(?: \(.*\))?$"#) {
            return person(m[0], "connection dropped", "'s connection dropped")
        }
        if let m = match(text, #"^(.+?)'s upload failed$"#) { return person(m[0], "couldn't send it") }
        if let m = match(text, #"^the connection to (.+?) closed$"#) { return person(m[0], "hung up") }
        if let m = match(text, #"^(.+?) declined: (.+)$"#) {
            let why = m[1].lowercased()
            if why.contains("not shared") { return person(m[0], "stopped sharing it") }
            if why.contains("banned") { return person(m[0], "doesn't share with you") }
            if ["too many", "queue", "megabytes", "limit"].contains(where: why.contains) {
                return person(m[0], "queue is full", "'s queue is full")
            }
            return person(m[0], "said no")
        }
        if let m = match(text, #"^there's no soulseek user called (.+)$"#) { return person(m[0], "gone", " is gone") }
        if match(text, #"not connected to soulseek|soulseek-unavailable|soulseek isn't connected"#) != nil {
            return thing("Soulseek isn't connected")
        }
        // A safety fact: the music folder is the problem, not the copy.
        if match(text, #"^couldn't save the file"#) != nil { return thing("Couldn't save to your music folder") }

        // Hunts and downloads (delune-server: hunts.rs, downloads.rs).
        if match(text, #"^(the download was abandoned|stopped|stopped from downloads)$"#) != nil { return thing("Stopped") }
        if match(text, #"^nothing arrived for half an hour$"#) != nil { return thing("Stalled for 30 minutes") }
        if match(text, #"^it was removed from downloads$"#) != nil { return thing("Removed from Downloads") }
        if match(text, #"^a file couldn't be downloaded$"#) != nil { return thing("A track failed") }
        if match(text, #"^delune restarted before this finished"#) != nil { return thing("Interrupted by a restart") }
        if match(text, #"^its album hunt is on it$"#) != nil { return thing("Already being fetched") }
        if isSilent(text) { return nil }

        // The outside downloader (delune-server: external.rs).
        if match(text, #"isn't on deezer"#) != nil { return thing("Not on Deezer") }
        if let m = match(text, #"^not found with (.+)$"#) { return missed(m[0], said: nil) }
        if match(text, #"^the command didn't leave any music behind$"#) != nil { return missed(nil, said: nil) }
        if let m = match(text, #"^(.+?) finished(?: \([^)]*\))? but left no files(?:\. last line: (.*))?$"#) {
            return missed(m[0], said: m.count > 1 ? m[1] : nil)
        }
        if let m = match(text, #"^(.+?) stopped \([^)]*\)(?:\.? last line: (.*))?$"#) {
            // Its last line says why, more often than not; without one it simply failed.
            if m.count > 1, saysWhy(m[1]) { return missed(m[0], said: m[1]) }
            return person(downloader ?? m[0], "failed")
        }
        if let m = match(text, #"^(.+?) didn't get anything$"#) { return person(downloader ?? m[0], "didn't get anything") }
        if let downloader, let m = match(text, #"^(.+?): (.+)$"#), m[0].caseInsensitiveCompare(downloader) == .orderedSame {
            return missed(m[0], said: m[1])
        }

        // The app's own words for the server's answers (APIClient).
        if match(text, #"^you don't have permission"#) != nil { return thing("Not allowed") }
        if match(text, #"^that isn't there any more$"#) != nil { return thing("Gone") }
        if match(text, #"^your server is busy"#) != nil { return thing("Server's busy") }
        if match(text, #"^(something went wrong on your server|that didn't work\. try again)$"#) != nil {
            return thing("Something went wrong")
        }

        // Anything else is already someone's words: one line of it, as it was (so a line that's
        // plain already comes back the same).
        let line = firstLine(text)
        return Said(who: nil, why: line.lowercasedFirst, line: line)
    }

    /// Says what the screen shows already, or nothing a person can act on: no line at all.
    static func isSilent(_ raw: String) -> Bool {
        match(raw, #"^\d+ (copy|copies) didn't work out\.?$"#) != nil
            || match(raw, #"already downloading, or found a copy|already being handed over|no downloader is set up|download isn't running|already running or finished|isn't waiting for a turn"#) != nil
    }

    /// A downloader's last line that only says it found nothing (the same table as the web and
    /// external.rs `says_not_found`).
    static func isNotFound(_ line: String) -> Bool {
        match(line, #"no results|no tracks found|not available|not found|couldn't find|could not find|unable to find|no match|nothing found|^0 results"#) != nil
    }

    /// Whether a downloader's line says why it didn't work: it reads like an error and isn't a
    /// timing, progress or summary line ("Elapsed time for this download loop: 5s", "42%", "Done").
    /// The same table as external.rs `says_why` and the web's plain-reason.ts.
    static func saysWhy(_ line: String) -> Bool {
        guard let text = clean(line), !noise.contains(where: { match(text, $0) != nil }) else { return false }
        return match(text, errorWords) != nil || match(text, httpFailure) != nil
    }

    /// Word edges, split the way the server splits them (external.rs `is_noise`).
    private static let edge = "(?:^|[^a-z0-9%/.])"
    private static let end = "(?:$|[^a-z0-9%/.])"
    private static let noise = [
        #"^[^a-z0-9]*(?:elapsed|time|took|total|done|finished|complete|completed|summary|progress|speed|eta|remaining)(?![a-z])"#,
        #"^[^a-z]*$"#,
        edge + #"\d[\d.]*%"# + end,
        edge + #"[\d.]*(?:b|kb|mb|gb|kib|mib|gib)/s"# + end,
        #"^[^a-z0-9]*(?:downloading|downloaded|processing|fetching|tracks?)(?![a-z]).*"# + edge + #"\d[\d.]*/\d[\d.]*"# + end,
        edge + #"0[^a-z0-9%/.]+(?:fail|error)"#,
        edge + #"(?:fail|error)[a-z0-9%/.]*[^a-z0-9%/.]+0"# + end,
    ]
    private static let errorWords =
        #"error|fail|not found|no results|no tracks|nothing found|no match|not available|unavailable|couldn't|could not|can't|cannot|unable|denied|invalid|unsupported|not supported|refused|rejected|forbidden|unauthori|not allowed|exception|panic|fatal|timed out|timeout|rate limit|too many requests|expired|missing|no such|blocked|quota|abort"#
    private static let httpFailure = #"(?:http|status|code|response)[^a-z0-9]*(?:(?:1\.[01]|2) +)?[45]\d\d(?!\d)"#

    // MARK: Helpers

    private static func clean(_ text: String?) -> String? {
        guard let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return nil }
        return text
    }

    private static func firstLine(_ text: String) -> String {
        let line = text.split(whereSeparator: \.isNewline).first.map(String.init) ?? text
        return line.count > 120 ? String(line.prefix(119)) + "…" : line
    }

    private static func capitalised(_ text: String) -> String {
        text.prefix(1).uppercased() + text.dropFirst()
    }

    /// The capture groups of `pattern` in `text` (case-insensitive), or nil when it doesn't match.
    /// Groups that didn't take part are left out at the end.
    private static func match(_ text: String, _ pattern: String) -> [String]? {
        guard let regex = try? NSRegularExpression(pattern: pattern, options: [.caseInsensitive]) else { return nil }
        let range = NSRange(text.startIndex..., in: text)
        guard let found = regex.firstMatch(in: text, range: range) else { return nil }
        var groups: [String] = []
        if found.numberOfRanges > 1 {
            for i in 1..<found.numberOfRanges {
                guard let r = Range(found.range(at: i), in: text) else { break }
                groups.append(String(text[r]))
            }
        }
        return groups
    }
}
