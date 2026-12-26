import Foundation

/// One look for every status in the app: the hunt sheet, a download's page, the album page's status
/// button, toasts and reason lines. Progress looks like progress (a bar when how far is known), a
/// failure looks like a failure (a red triangle), something that needs you is orange, done is green
/// (iOS system sheets and Apple Music's downloads). Decided from the state alone, so it can be tested.
enum StatusLook: Equatable, Sendable {
    /// Something is happening now: a bar when how far is known, a spinner when it isn't.
    case progress(StatusProgress?)
    /// It didn't work: red.
    case failed
    /// It needs you, or it missed: orange.
    case attention(symbol: String)
    /// Done, ready, or free: green.
    case good(symbol: String)
    /// Nothing happening right now.
    case quiet(symbol: String)

    /// The one mark for a failure, everywhere: toasts, reason lines, rows, sheets.
    static let failedSymbol = "exclamationmark.triangle.fill"

    var tone: StatusTone {
        switch self {
        case .progress: .busy
        case .failed: .danger
        case .attention: .warning
        case .good: .good
        case .quiet: .quiet
        }
    }

    /// The status's mark; progress draws its own.
    var symbol: String? {
        switch self {
        case .progress: nil
        case .failed: Self.failedSymbol
        case .attention(let symbol), .good(let symbol), .quiet(let symbol): symbol
        }
    }

    var isProgress: Bool { if case .progress = self { true } else { false } }
}

/// The colour a status is drawn in (Palette maps it).
enum StatusTone: Equatable, Sendable {
    case quiet, busy, good, warning, danger
}

/// How far something has got: tracks done of tracks, and the bar's fill when it's known.
struct StatusProgress: Equatable, Sendable {
    var done: Int
    var total: Int
    /// 0...1; the bytes when the server knows them, else the tracks.
    var fraction: Double

    /// "5 of 12".
    var count: String { "\(done) of \(total)" }
}

extension DownloadJob {
    /// Tracks done of tracks, with the bytes as the bar's fill when they're known. Nil until there's
    /// something to count.
    var trackProgress: StatusProgress? {
        let tracks = files.filter { JobDescription.isAudio($0.name) }
        guard !tracks.isEmpty else { return nil }
        let done = tracks.filter { $0.status == .done }.count
        let fraction = totalBytes > 0 ? progress : Double(done) / Double(tracks.count)
        return StatusProgress(done: done, total: tracks.count, fraction: fraction)
    }

    /// A download's status in the one look: its page, and Release's progress row.
    var look: StatusLook {
        if isPlaceholder { return status == .failed ? .failed : .progress(nil) }
        switch status {
        case .downloading: return .progress(trackProgress)
        case .queued: return .progress(nil)
        case .ready:
            return review == .checking || review == .waiting ? .progress(nil) : .good(symbol: "checkmark.circle.fill")
        case .imported: return .good(symbol: "checkmark.circle.fill")
        case .failed: return .failed
        case .cancelled: return .quiet(symbol: "pause.circle")
        case .unknown: return .quiet(symbol: "circle.dotted")
        }
    }

    /// The status block's title: the state in a word or two, or the failure in one plain sentence.
    var statusTitle: String {
        switch status {
        case .downloading: return isPlaceholder ? "Starting" : "Downloading"
        case .queued: return isPlaceholder ? "Starting" : "Waiting"
        default: return JobDescription.describe(self)
        }
    }

    /// The line under the title, only when it adds something: whose copy it is, or where it is in line.
    var statusDetail: String? {
        guard !isPlaceholder else { return nil }
        switch status {
        case .downloading: return username.isEmpty ? nil : "From \(username)"
        case .queued: return JobDescription.describe(self)
        default: return nil
        }
    }
}

/// Where tapping a hunt's status goes. A status that's only information opens nothing over the
/// page: it's already shown where you are (the album page, the row's ring). A sheet is only for a
/// choice to make or something that went wrong.
enum HuntOpen: Equatable, Sendable {
    /// Ready for someone who imports: its review, as before.
    case review(String)
    /// Busy, or nothing to choose: the status stays where it is (the album page's button shows
    /// it inline, a row opens the album page).
    case inPlace
    /// A choice to make, or a problem with one way out: the hunt's sheet, sized to what's in it.
    case sheet
}

extension Hunt {
    /// The album's page for this hunt: where a status that's only information opens.
    var albumHit: AlbumHit { AlbumHit(title: album, artist: artist, year: year, cover: cover) }
}

extension HuntSheetPlan {
    /// Where tapping this hunt's status goes, for this person.
    static func open(_ hunt: Hunt, me: Me?, plan: HuntSheetPlan) -> HuntOpen {
        if hunt.status == .review, me?.canImport ?? true, let job = hunt.downloadId { return .review(job) }
        if hunt.isPlaceholder || hunt.isBusy { return .inPlace }
        let choice = plan.primary != .none || hunt.controls(for: me).pick || hunt.controls(for: me).anyway
        return choice || plan.reason != nil || plan.triedCount > 0 ? .sheet : .inPlace
    }

    /// The hunt's status in the one look. A tap that didn't go is a failure; a miss, a pick, or no
    /// FLAC needs you; a free copy or a finished one is good.
    static func look(_ hunt: Hunt, me: Me?, job: DownloadJob?, reason: Reason?) -> StatusLook {
        if hunt.didntStart || reason?.failed == true { return .failed }
        if hunt.isPlaceholder || hunt.isBusy {
            return .progress(hunt.status == .downloading && job?.isRunning == true ? job?.trackProgress : nil)
        }
        if hunt.freeOffer != nil { return .good(symbol: "gift.fill") }
        switch hunt.status {
        case .review, .done: return .good(symbol: "checkmark.circle.fill")
        case .needsPick:
            return Hunt.mayPickCopies(me) ? .attention(symbol: "hand.point.up.left.fill") : .quiet(symbol: "clock")
        case .watching:
            if hunt.fallbackMissed != nil || hunt.offersLossy { return .attention(symbol: StatusLook.failedSymbol) }
            return .quiet(symbol: "clock")
        case .cancelled: return .quiet(symbol: "stop.circle")
        default: return .quiet(symbol: "circle.dotted")
        }
    }
}
