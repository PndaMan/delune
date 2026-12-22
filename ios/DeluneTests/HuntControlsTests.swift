import Testing

@testable import Delune

// MARK: - Hunts: no pick or retry for someone the server would refuse

@Suite struct HuntControlsTests {
    private func me(_ role: Role, admin: Bool = false, canImport: Bool) -> Me {
        Me(username: "sam", admin: admin, permissions: role.permissions ?? .all, role: role, canImport: canImport,
           mode: .navidrome, avatar: nil, token: nil)
    }

    private var admin: Me { me(.admin, admin: true, canImport: true) }
    private var listener: Me { me(.listener, canImport: false) }

    private func hunt(_ status: HuntStatus, noFlac: Bool = false) -> Hunt {
        var hunt = Hunt.placeholder(for: HuntRequest(artist: "Mitski", album: "Be the Cowboy"), by: "sam")
        hunt.id = "h1"
        hunt.status = status
        hunt.noFlac = noFlac
        let candidate = Candidate(
            id: "c1", username: "lowtide", folder: "@@music\\Mitski", title: "Be the Cowboy", parent: "Mitski",
            files: [], audioFiles: 13, totalBytes: 1, durationSecs: 1, quality: nil, qualityLabel: "FLAC",
            qualityRank: 0, mixedQuality: false, hasCover: false, freeSlot: true, avgSpeed: 0, queueLength: 0, peer: nil)
        hunt.options = [HuntOption(candidate: candidate, matched: 13, expected: 14, problems: [])]
        return hunt
    }

    @Test func aListenerGetsNoPickGetAnywayOrSearchAgain() {
        for hunt in [hunt(.needsPick), hunt(.watching, noFlac: true), hunt(.cancelled)] {
            let controls = hunt.controls(for: listener)
            #expect(!controls.pick && !controls.anyway && !controls.retry && !controls.findByHand)
            #expect(!controls.waitsOnYou)
        }
        #expect(!hunt(.review).controls(for: listener).review)
    }

    @Test func aListenerReadsBeingLookedAtThenDownloadingThenReady() {
        #expect(hunt(.needsPick).label(for: listener) == "Being looked at")
        #expect(hunt(.downloading).label(for: listener) == "Downloading")
        #expect(hunt(.review).label(for: listener) == "Ready")
    }

    @Test func anAdminGetsThePickAndSearchAgain() {
        let pick = hunt(.needsPick).controls(for: admin)
        #expect(pick.pick && pick.retry && pick.waitsOnYou)
        #expect(hunt(.watching, noFlac: true).controls(for: admin).anyway)
        #expect(hunt(.review).controls(for: admin).review)
        #expect(hunt(.needsPick).label(for: admin) == "Pick a copy")
        #expect(hunt(.review).label(for: admin) == "Ready to review")
    }
}
