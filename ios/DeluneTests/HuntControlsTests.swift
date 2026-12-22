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

// MARK: - Downloads badge: only what this person can act on

@Suite struct DownloadsBadgeTests {
    private func me(_ role: Role, username: String = "sam") -> Me {
        Me(username: username, admin: role == .admin, permissions: role.permissions ?? .all, role: role,
           canImport: role != .listener, mode: .navidrome, avatar: nil, token: nil)
    }

    private func hunt(_ id: String, _ status: HuntStatus) -> Hunt {
        var hunt = Hunt.placeholder(for: HuntRequest(artist: "Mitski", album: id), by: "sam")
        hunt.id = id
        hunt.status = status
        return hunt
    }

    private func ready(_ id: String, for person: String?) -> DownloadJob {
        DownloadJob(id: id, username: "lowtide", folder: "@@music\\\(id)", title: id, parent: "Mitski", createdAt: 1,
                    status: .ready, files: [], bytes: 0, totalBytes: 0, review: .ready, requestedBy: person,
                    importedTo: nil, importedAt: nil, priority: nil, waitingForSlot: nil, error: nil)
    }

    private func request(_ id: String, _ status: RequestStatus) -> MusicRequest {
        MusicRequest(id: id, requestedBy: "priya", requestedAt: 1, title: id, artist: "Mitski", query: id, link: nil,
                     qualityLabel: nil, note: nil, status: status, decidedBy: nil, decidedAt: nil, reason: nil,
                     downloadId: nil, wishlistId: nil)
    }

    private var hunts: [Hunt] { [hunt("a", .needsPick), hunt("b", .needsPick), hunt("c", .downloading)] }

    @Test func picksCountForPeopleWhoMayPick() {
        for role in [Role.admin, .manager, .member] {
            #expect(Hunt.badgeCount(ready: [ready("r", for: "sam")], hunts: hunts, requests: [], me: me(role)) == 3)
        }
    }

    @Test func aListenersWaitingPicksAndOthersReviewsDontCount() {
        let listener = me(.listener)
        #expect(Hunt.badgeCount(ready: [], hunts: hunts, requests: [], me: listener) == 0)
        // Waiting on someone else's approval: Review shows it disabled, so it's not theirs to do.
        #expect(Hunt.badgeCount(ready: [ready("r", for: "sam")], hunts: hunts, requests: [], me: listener) == 0)
    }

    @Test func aMemberCountsOnlyTheirOwnReadyAlbums() {
        let member = me(.member)
        let list = [ready("mine", for: "sam"), ready("theirs", for: "maya"), ready("nobodys", for: nil)]
        #expect(Hunt.badgeCount(ready: list, hunts: [], requests: [], me: member) == 2)
        #expect(Hunt.badgeCount(ready: list, hunts: [], requests: [], me: me(.admin)) == 3, "approvers import anyone's")
    }

    @Test func pendingRequestsCountForApproversOnly() {
        let asked = [request("p1", .pending), request("p2", .pending), request("s", .searching), request("d", .declined)]
        #expect(Hunt.badgeCount(ready: [], hunts: [], requests: asked, me: me(.admin)) == 2)
        #expect(Hunt.badgeCount(ready: [], hunts: [], requests: asked, me: me(.member)) == 0)
        #expect(Hunt.badgeCount(ready: [], hunts: [], requests: asked, me: nil) == 0)
    }
}
