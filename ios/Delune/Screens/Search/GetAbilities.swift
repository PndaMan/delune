import Foundation

/// What one person may do to get an album, from their permissions; the server refuses the rest
/// (web: hunts.ts getAbilities). People without the search permission never see Find or Search
/// Soulseek: they get the catalogue and Ask for it, as Overseerr puts Request where Get would be.
struct GetAbilities: Equatable, Sendable {
    /// Search Soulseek: the search permission.
    var searchSoulseek: Bool
    /// Get best copy: search and download.
    var hunt: Bool
    /// Ask for it: may ask, can't get it themselves.
    var ask: Bool
    /// "Fetch with <name>": the settings permission and a downloader that's ready.
    var fetchWith: String?
    /// "Fetch with Deezer": the settings permission and each integration switched on and connected,
    /// in the order hunts try them (web: `me.permissions.settings ? me.integrations : []`).
    var integrations: [IntegrationDownloader]

    init(_ me: Me?) {
        let permissions = me?.permissions
        searchSoulseek = permissions?.search ?? true
        hunt = (permissions?.search ?? true) && (permissions?.download ?? true)
        ask = !hunt && (permissions?.request ?? false)
        fetchWith = permissions?.settings == true ? me?.external.flatMap { $0.ready ? $0.name : nil } : nil
        integrations = permissions?.settings == true ? me?.integrations ?? [] : []
    }

    /// Fetch with can go for this album: no hunt yet, or one waiting on Soulseek with nothing on its
    /// way, including after a fetch that missed (by hand it may go again; the fallback goes once).
    static func canFetch(_ hunt: Hunt?) -> Bool {
        guard let hunt else { return true }
        guard !hunt.isPlaceholder, hunt.downloadId == nil else { return false }
        return hunt.status == .watching || hunt.status == .needsPick
    }

    /// Fetch with is the main button when Soulseek has nothing: the search found no copy, or the
    /// album's hunt waits with nothing to pick. Once the downloader has had its go (and missed),
    /// Search again leads and "Try <name> again" waits under ⋯.
    static func fetchLeads(_ hunt: Hunt?, soulseekEmpty: Bool) -> Bool {
        guard let hunt else { return soulseekEmpty }
        guard hunt.fallbackMissed == nil, hunt.fallbackTried != true else { return false }
        return hunt.status == .watching && (hunt.options.isEmpty || hunt.noFlac == true)
    }

    /// "Fetch with <name>", or "Try <name> again" once it has missed.
    static func fetchTitle(_ name: String, hunt: Hunt?) -> String {
        hunt.map { $0.fallbackMissed != nil || $0.fallbackTried == true } == true ? "Try \(name) again" : "Fetch with \(name)"
    }
}

/// Where a fetch with the downloader is, for the page that started it. The server imports some by
/// itself, so a page can go from fetching to in the library with no Review between.
enum FetchStatus: Equatable, Sendable {
    case going, inReview, inLibrary, missed
    /// Stopped by someone: it can be asked for again.
    case stopped

    /// `job` as the downloads list has it; nil just after starting, before the list does.
    init(_ job: DownloadJob?) {
        switch job?.status {
        case .ready: self = .inReview
        case .imported: self = .inLibrary
        case .failed: self = .missed
        case .cancelled: self = .stopped
        case .queued, .downloading, .unknown, nil: self = .going
        }
    }

    /// Words for a page that only says where it is, or nil when the button should be back.
    func label(going: String) -> String? {
        switch self {
        case .going: going
        case .inReview: "In Review"
        case .inLibrary: "In your library"
        case .missed, .stopped: nil
        }
    }

    /// The words for a pasted link: the download this page started, or the downloader's own for that title.
    /// A title alone can be another song, or one deleted since, so a finished one counts for an hour.
    static func label(
        ofFetch title: String, by downloader: String, started: String?, in jobs: [DownloadJob], going: String, now: Date = Date()
    ) -> String? {
        let recent = Int64(now.timeIntervalSince1970) - 3600
        return jobs
            .filter {
                if $0.id == started { return true }
                guard $0.username == downloader, $0.title == title else { return false }
                return $0.status != .imported || ($0.importedAt ?? 0) >= recent
            }
            .compactMap { FetchStatus($0).label(going: going) }.first
    }
}

extension DownloadsModel {
    /// Where download `id` is, as a fetch the page started.
    func fetchStatus(_ id: String) -> FetchStatus { FetchStatus(job(id: id)) }
}

extension AppModel {
    /// What this person may do to get an album (`GetAbilities`).
    var getting: GetAbilities { GetAbilities(me) }
    /// The search permission: Soulseek searches and every Find on Soulseek.
    var canSearch: Bool { me?.permissions.search ?? true }
}
