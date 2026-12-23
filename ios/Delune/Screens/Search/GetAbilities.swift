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

    init(_ me: Me?) {
        let permissions = me?.permissions
        searchSoulseek = permissions?.search ?? true
        hunt = (permissions?.search ?? true) && (permissions?.download ?? true)
        ask = !hunt && (permissions?.request ?? false)
        fetchWith = permissions?.settings == true ? me?.external.flatMap { $0.ready ? $0.name : nil } : nil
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

extension AppModel {
    /// What this person may do to get an album (`GetAbilities`).
    var getting: GetAbilities { GetAbilities(me) }
    /// The search permission: Soulseek searches and every Find on Soulseek.
    var canSearch: Bool { me?.permissions.search ?? true }
}
