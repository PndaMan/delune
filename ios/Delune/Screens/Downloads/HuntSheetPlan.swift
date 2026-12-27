import Foundation

/// What a hunt's sheet shows one person, decided from the hunt alone so it can be tested: the one
/// big button for its state, what waits under ⋯, the one line under the status, and the copies
/// it tried, grouped by why (App Store and Apple Music: one action, the rest in a menu).
struct HuntSheetPlan: Equatable {
    /// The sheet's one big button.
    enum Primary: Equatable {
        /// Busy, or the copies are the list: no big button.
        case none
        case review
        /// A free copy delune can fetch.
        case getFree
        /// A free copy that's only on Bandcamp.
        case openBandcamp
        /// Fetch with the outside downloader.
        case fetch(String)
        case searchAgain
        /// No FLAC anywhere: show the lossy copies in place.
        case getLossy
    }

    /// What ⋯ holds, in this order.
    enum MenuItem: Equatable {
        case searchAgain
        case fetch(String)
        /// The downloader, once it has missed.
        case fetchAgain(String)
        /// "Fetch with Deezer": one per integration switched on and connected, in source order.
        case fetchWithIntegration(IntegrationDownloader)
        case findOnSoulseek
        case getLossy
        case openAlbum
        /// Turn down a free copy.
        case notNow
        case stop
    }

    /// The line under the status: why, in plain words. `failed` is a tap that didn't go (red);
    /// otherwise it's what the hunt found out (quiet).
    struct Reason: Equatable {
        var text: String
        var failed: Bool
    }

    /// One line of the tried copies: who, and the one reason they share.
    struct Tried: Equatable {
        var names: [String]
        /// Empty when the line above says it already.
        var why: String
    }

    var primary: Primary
    var menu: [MenuItem]
    var status: String
    var reason: Reason?
    var tried: [Tried]
    /// "Tried 5 copies": every copy that didn't work out.
    var triedCount: Int
    /// The status in the app's one look: progress, failed, needs you, good or quiet (`StatusLook`).
    var look: StatusLook
    /// The status block's title: the state in a word or two, or a failure in one plain sentence.
    var title: String
    /// The one line under the title, only when it adds something.
    var detail: String?
    /// Where tapping the status goes: in place, the sheet, or the review.
    var open: HuntOpen

    /// `fetchWith` is the downloader this person may use (`GetAbilities.fetchWith`); `canOpenAlbum`
    /// is true when the sheet was opened somewhere other than the album's page.
    /// `job` is the hunt's download, for how far it has got. `integrations` are the services this
    /// person may fetch with (`GetAbilities.integrations`).
    init(hunt: Hunt, me: Me?, fetchWith: String?, integrations: [IntegrationDownloader] = [],
         canOpenAlbum: Bool = false, job: DownloadJob? = nil) {
        let controls = hunt.controls(for: me)
        let freeOffer = hunt.mayGetFree(me) ? hunt.freeOffer : nil
        let downloader = GetAbilities.canFetch(hunt) ? fetchWith : nil
        let missed = hunt.fallbackMissed != nil || hunt.fallbackTried == true

        let primary: Primary
        if hunt.isPlaceholder || hunt.isBusy {
            primary = .none
        } else if let freeOffer {
            primary = freeOffer.fetchable ? .getFree : .openBandcamp
        } else if hunt.status == .review, controls.review {
            primary = .review
        } else if controls.pick {
            primary = .none
        } else if controls.anyway {
            primary = .getLossy
        } else if let downloader, hunt.status == .watching, !missed {
            primary = .fetch(downloader)
        } else if controls.retry {
            primary = .searchAgain
        } else {
            primary = .none
        }
        self.primary = primary

        var menu: [MenuItem] = []
        if controls.retry, primary != .searchAgain, !hunt.isPlaceholder { menu.append(.searchAgain) }
        if let downloader, primary != .fetch(downloader), !hunt.isPlaceholder {
            menu.append(missed ? .fetchAgain(downloader) : .fetch(downloader))
        }
        if GetAbilities.canFetch(hunt), !hunt.isPlaceholder, hunt.onlyMissing != true {
            menu += integrations.map(MenuItem.fetchWithIntegration)
        }
        if controls.findByHand { menu.append(.findOnSoulseek) }
        if controls.anyway, primary != .getLossy { menu.append(.getLossy) }
        if canOpenAlbum { menu.append(.openAlbum) }
        if freeOffer != nil { menu.append(.notNow) }
        if hunt.isActive { menu.append(.stop) }
        self.menu = menu

        let status = hunt.freeOffer?.label ?? hunt.label(for: me)
        let reason = Self.reason(hunt, status: status)
        self.status = status
        self.reason = reason

        let failed = Hunt.mayPickCopies(me) ? hunt.failedAttempts : []
        triedCount = failed.count
        tried = Self.group(failed, said: reason?.text)

        let look = Self.look(hunt, me: me, job: job, reason: reason)
        self.look = look
        if let reason, reason.failed {
            // A failure says what went wrong, once: the state is in the button under it.
            title = reason.text
            detail = nil
        } else if look.isProgress {
            title = status
            let running = job.flatMap { $0.isRunning ? $0 : nil }
            detail = hunt.status == .downloading && hunt.fetchingWith == nil ? running?.statusDetail : nil
        } else {
            title = status
            detail = reason?.text
        }
        open = .sheet
        open = Self.open(hunt, me: me, plan: self)
    }

    /// One reason line, in plain words: a tap that didn't go, else why the downloader missed,
    /// else the hunt's own note. Never what the status or the tried copies already say.
    static func reason(_ hunt: Hunt, status: String) -> Reason? {
        let found: Reason?
        if let reason = hunt.reason, let line = PlainReason.line(reason, downloader: hunt.fallbackMissed) {
            found = Reason(text: line, failed: true)
        } else if let missed = hunt.plainMissed {
            found = Reason(text: missed, failed: false)
        } else if hunt.freeOffer == nil, !hunt.isBusy, let line = PlainReason.line(hunt.message, downloader: hunt.fallbackMissed) {
            found = Reason(text: line, failed: false)
        } else {
            found = nil
        }
        guard let found, found.text.caseInsensitiveCompare(status) != .orderedSame else { return nil }
        return found
    }

    /// The copies that didn't work out, one line per reason in the order they were tried
    /// ("anna, bob, carl: offline"). The downloader's line drops its reason when the line under the
    /// status already says it.
    static func group(_ attempts: [HuntAttempt], said: String?) -> [Tried] {
        var groups: [Tried] = []
        for attempt in attempts {
            let name = attempt.external ?? (attempt.username.isEmpty ? "Nobody" : attempt.username)
            let plain = PlainReason.said(attempt.reason, downloader: attempt.external, who: attempt.username)
            var why = plain?.why ?? attempt.outcome.label.lowercasedFirst
            if attempt.external != nil, let said, let line = plain?.line,
               line.caseInsensitiveCompare(said) == .orderedSame {
                why = ""
            }
            if let i = groups.firstIndex(where: { $0.why == why }) {
                if !groups[i].names.contains(name) { groups[i].names.append(name) }
            } else {
                groups.append(Tried(names: [name], why: why))
            }
        }
        return groups
    }
}

extension Hunt {
    /// Copies that were tried and didn't work out.
    var failedAttempts: [HuntAttempt] { attempts.filter { $0.outcome != .running && $0.outcome != .ready } }

    /// Why the downloader's fetch missed, in plain words ("spotty couldn't find it"): the picks are
    /// back on offer. The status line says Pick a copy, so this is the line under it.
    var missedLine: String? {
        guard status == .needsPick, let message else { return nil }
        if fallbackMissed != nil { return plainMissed }
        return message.hasPrefix("Not found with") ? PlainReason.line(message) : nil
    }
}

extension HuntSheetPlan.MenuItem {
    /// What the item says in ⋯.
    var title: String {
        switch self {
        case .searchAgain: "Search again"
        case .fetch(let name): "Fetch with \(name)"
        case .fetchAgain(let name): "Try \(name) again"
        case .fetchWithIntegration(let service): "Fetch with \(service.name)"
        case .findOnSoulseek: "Find on Soulseek"
        case .getLossy: "Get a lossy copy"
        case .openAlbum: "Open album"
        case .notNow: "Not now"
        case .stop: "Stop"
        }
    }

    var systemImage: String {
        switch self {
        case .searchAgain: "arrow.clockwise"
        case .fetch, .fetchAgain, .fetchWithIntegration: "square.and.arrow.down"
        case .findOnSoulseek: "magnifyingglass"
        case .getLossy: "arrow.down.to.line"
        case .openAlbum: "square.stack"
        case .notNow: "hand.raised.slash"
        case .stop: "xmark"
        }
    }
}
