import Foundation

/// Design options for the status sheets (a hunt's or a download's sheet over the album page), drawn
/// for the owner to pick from. Demo only: nothing here is reachable outside `-demo-screen`, and the
/// shipping sheet (`HuntDetailView`) is unchanged.
///
/// `-demo-screen sheet-<option>-<state>` opens the state's album page with that option's sheet over
/// it: `now` is today's sheet, `a1` to `a3` the options.
enum StatusOptions {
    enum Option: String, CaseIterable, Sendable { case now, a1, a2, a3 }
    enum State: String, CaseIterable, Sendable { case waiting, busy, pick, missed, failed, done }

    static let names: [String] = Option.allCases.flatMap { option in
        State.allCases.map { "sheet-\(option.rawValue)-\($0.rawValue)" }
    }

    static func parse(_ name: String) -> (option: Option, state: State)? {
        let parts = name.split(separator: "-").map(String.init)
        guard parts.count == 3, parts[0] == "sheet", let option = Option(rawValue: parts[1]),
              let state = State(rawValue: parts[2]) else { return nil }
        return (option, state)
    }

    /// The download behind a state, from the demo's own downloads.
    static func jobID(_ state: State) -> String? {
        switch state {
        case .busy: "job-ok-computer"
        case .waiting: "job-jubilee"
        case .done: "job-punisher"
        default: nil
        }
    }

    /// The hunt each state shows, from the demo's fixtures: a download under way, one waiting for a
    /// slot, copies to pick from, the downloader's miss after five tries, a tap the server refused,
    /// and one ready for review.
    static func hunt(_ state: State) -> Hunt {
        let ago = DemoFixtures.ago(minutes:)
        let tracks = { (album: DemoAlbum) in
            zip(album.tracks, album.seconds).enumerated().map {
                HuntTrack(disc: 1, position: $0.offset + 1, title: $0.element.0, durationSecs: $0.element.1)
            }
        }
        func plain(_ album: DemoAlbum, _ status: HuntStatus, job: String?) -> Hunt {
            Hunt(id: "opt-\(state.rawValue)", artist: album.artist, album: album.title, year: album.year, cover: album.cover,
                 tracks: tracks(album), requestedBy: "aidan", createdAt: ago(30), status: status, minQuality: .lossless,
                 attempts: job.map { [HuntAttempt(username: DemoFixtures.job($0).username, folder: DemoFixtures.job($0).folder,
                                                   qualityLabel: "FLAC", jobId: $0, outcome: .running, picked: false,
                                                   startedAt: ago(4))] } ?? [],
                 options: [], downloadId: job, lastSearched: ago(5))
        }
        var hunt: Hunt
        switch state {
        case .busy: hunt = plain(DemoCatalogue.okComputer, .downloading, job: jobID(state))
        case .waiting: hunt = plain(DemoCatalogue.jubilee, .downloading, job: jobID(state))
        case .done: hunt = plain(DemoCatalogue.punisher, .review, job: jobID(state))
        case .pick:
            hunt = DemoFixtures.hunts[0]
            hunt.tracks = tracks(DemoCatalogue.desire)
        case .missed:
            hunt = DemoFixtures.triedHunt
            hunt.tracks = tracks(DemoCatalogue.untrue)
        case .failed:
            let dragon = DemoCatalogue.dragon
            hunt = DemoFixtures.refusedHunt
            hunt.artist = dragon.artist
            hunt.album = dragon.title
            hunt.year = dragon.year
            hunt.cover = dragon.cover
            hunt.tracks = tracks(dragon)
        }
        hunt.id = "opt-\(state.rawValue)"
        return hunt
    }
}
