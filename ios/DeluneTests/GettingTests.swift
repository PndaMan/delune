import Foundation
import Testing

@testable import Delune

// MARK: - Getting a copy: who sees Find, Get, Ask and Fetch with, and when Try again shows

@Suite struct GettingTests {
    private func me(_ role: Role, admin: Bool = false, external: ExternalDownloader? = nil) -> Me {
        Me(username: "sam", admin: admin, permissions: role.permissions ?? .all, role: role, canImport: admin,
           mode: .navidrome, avatar: nil, token: nil, external: external)
    }

    private func hunt(_ status: HuntStatus, options: Int = 0, tried: Bool = false, downloading: Bool = false) -> Hunt {
        var hunt = Hunt.placeholder(for: HuntRequest(artist: "Boards of Canada", album: "Geogaddi"), by: "sam")
        hunt.id = "h1"
        hunt.status = status
        hunt.fallbackTried = tried
        hunt.downloadId = downloading ? "j1" : nil
        let candidate = Candidate(
            id: "c1", username: "lowtide", folder: "@@music\\BoC", title: "Geogaddi", parent: "Boards of Canada",
            files: [], audioFiles: 22, totalBytes: 1, durationSecs: 1, quality: nil, qualityLabel: "FLAC",
            qualityRank: 0, mixedQuality: false, hasCover: false, freeSlot: true, avgSpeed: 0, queueLength: 0, peer: nil)
        hunt.options = Array(repeating: HuntOption(candidate: candidate, matched: 20, expected: 23, problems: []), count: options)
        return hunt
    }

    @Test func listenersNeverSeeSoulseekAndAskInstead() {
        let listener = GetAbilities(me(.listener))
        #expect(!listener.searchSoulseek)
        #expect(!listener.hunt)
        #expect(listener.ask)
        #expect(listener.fetchWith == nil)
    }

    @Test func membersGetBestCopyAndFindButNoFetchWith() {
        let member = GetAbilities(me(.member, external: ExternalDownloader(name: "yt-dlp", ready: true)))
        #expect(member.searchSoulseek)
        #expect(member.hunt)
        #expect(!member.ask)
        #expect(member.fetchWith == nil, "the downloader needs the settings permission")
    }

    @Test func fetchWithNeedsSettingsAndAReadyDownloader() {
        #expect(GetAbilities(me(.admin, admin: true, external: ExternalDownloader(name: "yt-dlp", ready: true))).fetchWith == "yt-dlp")
        #expect(GetAbilities(me(.admin, admin: true, external: ExternalDownloader(name: "yt-dlp", ready: false))).fetchWith == nil)
        #expect(GetAbilities(me(.admin, admin: true)).fetchWith == nil, "an older server sends no downloader")
    }

    @Test func fetchWithGoesAgainAfterAMissButOnlyWhileItWaits() {
        #expect(GetAbilities.canFetch(nil))
        #expect(GetAbilities.canFetch(hunt(.watching)))
        #expect(GetAbilities.canFetch(hunt(.needsPick, options: 2)), "a pick list doesn't stop it by hand")
        #expect(GetAbilities.canFetch(hunt(.watching, tried: true)), "a fetch that missed can go again by hand")
        #expect(!GetAbilities.canFetch(hunt(.downloading, downloading: true)))
        #expect(!GetAbilities.canFetch(hunt(.review)))
        var placeholder = hunt(.watching)
        placeholder.id = StartKey.id("Boards of Canada", "Geogaddi")
        #expect(!GetAbilities.canFetch(placeholder))
    }

    @Test func fetchWithLeadsOnlyWhenSoulseekHasNothing() {
        #expect(GetAbilities.fetchLeads(nil, soulseekEmpty: true))
        #expect(!GetAbilities.fetchLeads(nil, soulseekEmpty: false))
        #expect(GetAbilities.fetchLeads(hunt(.watching), soulseekEmpty: false))
        #expect(!GetAbilities.fetchLeads(hunt(.needsPick, options: 2), soulseekEmpty: true), "picks come first")
        #expect(!GetAbilities.fetchLeads(hunt(.watching, tried: true), soulseekEmpty: false), "after a miss Search again leads")
        #expect(GetAbilities.fetchTitle("yt-dlp", hunt: hunt(.watching)) == "Fetch with yt-dlp")
        #expect(GetAbilities.fetchTitle("yt-dlp", hunt: hunt(.watching, tried: true)) == "Try yt-dlp again")
        #expect(GetAbilities.fetchTitle("yt-dlp", hunt: nil) == "Fetch with yt-dlp")
    }

    /// Another song can have the same title, and an import can be deleted again.
    @Test func anOldImportWithTheSameTitleDoesNotHideTheButton() {
        func label(_ status: JobStatus, importedAt: Int64? = nil, started: String? = nil) -> String? {
            let job = DownloadJob(id: "j", username: "yt-dlp", folder: "f", title: "Intro", parent: nil, createdAt: 1, status: status,
                                  files: [], bytes: 0, totalBytes: 0, review: .ready, importedAt: importedAt)
            return FetchStatus.label(ofFetch: "Intro", by: "yt-dlp", started: started, in: [job], going: "Fetching",
                                     now: Date(timeIntervalSince1970: 10_000))
        }
        #expect(label(.imported, importedAt: 1000) == nil)
        #expect(label(.imported, importedAt: 9000) == "In your library")
        #expect(label(.imported, importedAt: 1000, started: "j") == "In your library", "this page's own")
        #expect(label(.downloading) == "Fetching")
    }

    /// The server imports some fetches by itself, so a page goes straight from fetching to imported.
    @Test func aFetchEndsHoweverItEnds() {
        func label(_ status: JobStatus) -> String? {
            let job = DownloadJob(id: "j", username: "yt-dlp", folder: "f", title: "Karma Police", parent: nil, createdAt: 1,
                                  status: status, files: [], bytes: 0, totalBytes: 0, review: .ready)
            return FetchStatus(job).label(going: "Fetching")
        }
        #expect(FetchStatus(nil) == .going, "started, and not in the list yet")
        #expect(label(.downloading) == "Fetching")
        #expect(label(.ready) == "In Review")
        #expect(label(.imported) == "In your library")
        #expect(label(.failed) == nil, "the button's back")
        #expect(label(.cancelled) == nil)
    }

    @Test func tryAgainOnlyForTransientErrors() {
        #expect(APIError.offline.isTransient)
        #expect(APIError.transport("Couldn't talk to your server. Try again.").isTransient)
        #expect(APIError.server(status: 503, code: "http", message: "").isTransient)
        #expect(APIError.server(status: 429, code: "over-limit", message: "").isTransient)
        #expect(!APIError.server(status: 403, code: "forbidden", message: "").isTransient)
        #expect(!APIError.server(status: 409, code: "not-stopped", message: "").isTransient)
        #expect(!APIError.server(status: 409, code: "hunting", message: "").isTransient)
        #expect(!APIClient.failure(status: 405, data: Data()).isTransient, "an older server stays older")
        #expect(APIClient.failure(status: 404, data: Data()).needsNewerServer)
        #expect(!APIError.unauthorized.isTransient)
        #expect(!APIError.cancelled.isTransient)
    }

    @MainActor @Test func startsRememberWhetherTryingAgainCouldHelp() {
        let starts = Starts()
        starts.begin(["a", "b"])
        starts.finish(["a"], .offline)
        starts.finish(["b"], .server(status: 409, code: "hunting", message: "Its album hunt is on it."))
        #expect(starts.isTransient("a"))
        #expect(!starts.isTransient("b"))
        #expect(starts.reason("b") == "Its album hunt is on it.")
        starts.begin(["a"])
        #expect(!starts.isTransient("a"), "a new try starts clean")
        starts.finish(["b"])
        #expect(!starts.isTransient("b"))
    }

    @Test func aHuntViaTheDownloaderSaysSo() throws {
        var request = HuntRequest(artist: "Big Thief", album: "Dragon New Mountain I Believe in You")
        let plain = try #require(String(data: try APIClient.encoder.encode(request), encoding: .utf8))
        #expect(!plain.contains("via"), "older servers never see it")
        request.external = true
        let external = try #require(String(data: try APIClient.encoder.encode(request), encoding: .utf8))
        #expect(external.contains(#""via":"external""#))
    }

    @Test func theSessionSaysWhichDownloaderAndTheHuntKeepsItsPicks() throws {
        let me = try APIClient.decoder.decode(Me.self, from: Data(#"""
            {"username":"aidan","admin":true,"permissions":{"search":true,"download":true,"request":true,
             "skip_approval":true,"approve":true,"delete":true,"people":true,"settings":true,"soulseek":true},
             "can_import":true,"mode":"navidrome","avatar":null,"external":{"name":"yt-dlp","ready":true}}
            """#.utf8))
        #expect(me.external == ExternalDownloader(name: "yt-dlp", ready: true))
        #expect(GetAbilities(me).fetchWith == "yt-dlp")
    }
}
