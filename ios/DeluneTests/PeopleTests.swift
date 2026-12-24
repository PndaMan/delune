import Foundation
import Testing

@testable import Delune

// MARK: - People: rules, passwords, share text, fixtures

@Suite struct PeopleRuleTests {
    private func me(_ role: Role, admin: Bool = false, username: String = "max") -> Me {
        Me(username: username, admin: admin, permissions: role.permissions ?? .all, role: role, canImport: true,
           mode: .navidrome, avatar: nil, token: nil)
    }

    private func person(_ username: String, _ role: Role, admin: Bool = false) -> Person {
        Person(username: username, admin: admin, permissions: role.permissions ?? .all, role: role, lastLogin: 1,
               avatar: nil, sessions: 1)
    }

    @Test func managersEditMembersButNotThemselvesManagersOrAdmins() {
        let max = me(.manager)
        #expect(PeopleRules.mayEdit(max, person("sam", .member)))
        #expect(!PeopleRules.mayEdit(max, person("max", .manager)))
        #expect(!PeopleRules.mayEdit(max, person("mia", .manager)))
        #expect(!PeopleRules.mayEdit(max, person("ada", .admin, admin: true)))
        #expect(!PeopleRules.mayEdit(me(.member), person("sam", .listener)))
    }

    @Test func adminsEditManagersButNeverAdmins() {
        let ada = me(.admin, admin: true, username: "ada")
        #expect(PeopleRules.mayEdit(ada, person("mia", .manager)))
        #expect(!PeopleRules.mayEdit(ada, person("bea", .admin, admin: true)))
        #expect(PeopleRules.mayChangeAdmin(ada, person("bea", .admin, admin: true)))
        #expect(!PeopleRules.mayChangeAdmin(ada, person("ada", .admin, admin: true)))
    }

    @Test func managersNeverGrantPeopleOrSettings() {
        let max = me(.manager)
        #expect(!PeopleRules.mayGrant(max, .people))
        #expect(!PeopleRules.mayGrant(max, .settings))
        #expect(PeopleRules.mayGrant(max, .approve))
        #expect(!PeopleRules.mayPick(max, from: Role.member.permissions!, to: .manager))
        #expect(PeopleRules.mayPick(max, from: Role.member.permissions!, to: .listener))
        #expect(!PeopleRules.mayPick(max, from: Role.member.permissions!, to: .admin))
    }

    @Test func onlyNavidromeAdminsInviteAndResetSkipsAdmins() {
        #expect(PeopleRules.mayInvite(me(.admin, admin: true)))
        #expect(!PeopleRules.mayInvite(me(.manager)))
        #expect(PeopleRules.mayResetPassword(me(.manager), person("sam", .member)))
        #expect(!PeopleRules.mayResetPassword(me(.admin, admin: true, username: "ada"), person("bea", .admin, admin: true)))
        #expect(PeopleRules.serverAccess(me(.manager)) == .read)
        #expect(PeopleRules.serverAccess(me(.admin, admin: true)) == .edit)
        #expect(PeopleRules.serverAccess(me(.member)) == nil)
    }

    @Test func rolesReadFromSwitches() {
        #expect(Role.of(admin: false, Role.member.permissions!) == .member)
        #expect(Role.of(admin: true, Permissions()) == .admin)
        var custom = Role.member.permissions!
        custom.delete = true
        #expect(Role.of(admin: false, custom) == .custom)
    }

    @Test func limitsStepAndLabel() {
        #expect(Quota.step(nil, .perDay, by: 1) == 5)
        #expect(Quota.step(1, .atOnce, by: -1) == 1)
        #expect(Quota.label(5, .perDay) == "5 a day")
        #expect(Quota.label(2, .atOnce) == "2 at once")
        #expect(Quota.label(nil, .atOnce) == "No limit")
    }

    @Test func noLimitIsLeftOutOfTheBody() throws {
        let data = try APIClient.encoder.encode(Quota(albumsPerDay: 5, atOnce: nil))
        let body = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(body["albums_per_day"] as? Int == 5)
        #expect(body["at_once"] == nil)
    }
}

@Suite struct PasswordTests {
    #if canImport(UIKit)
    @Test func threeWordsFromTheBundledList() throws {
        #expect(Passwords.words.count > 7000)
        let password = try #require(Passwords.threeWords())
        let parts = password.split(separator: "-")
        #expect(parts.count == 3)
        #expect(parts.allSatisfy { Passwords.words.contains(String($0)) })
        #expect(password.count >= Passwords.minimum)
    }
    #endif

    @Test func indexesStayInRange() throws {
        for n in [1, 2, 7, 7772] {
            for _ in 0..<50 {
                let i = try #require(Passwords.secureIndex(below: n))
                #expect((0..<n).contains(i))
            }
        }
    }

    @Test func usernamesFollowTheName() {
        #expect(Usernames.suggest(from: "Nan Smith") == "nansmith")
        #expect(Usernames.suggest(from: "Zoë 2") == "zo2")
    }
}

@Suite struct ShareMessageTests {
    let all = ServerAddresses(publicUrl: "https://delune.example.com", publicUrlLocked: false,
                              navidromeUrl: "https://music.example.com", iosAppUrl: "https://testflight.apple.com/join/abc",
                              trashDays: 30)
    let none = ServerAddresses(publicUrl: nil, publicUrlLocked: false, navidromeUrl: "", iosAppUrl: nil, trashDays: 30)

    @Test func inviteMatchesTheWeb() {
        #expect(ShareMessage.invite(name: "Sam", username: "sam", password: "maple-orbit-velvet", addresses: all, fallback: "http://x")
            == [
                "Sam, you're in.",
                "delune: https://delune.example.com",
                "Navidrome: https://music.example.com",
                "iPhone app: https://testflight.apple.com/join/abc",
                "Open in the app: delune://connect?server=https%3A%2F%2Fdelune.example.com",
                "Username: sam",
                "Password: maple-orbit-velvet",
            ].joined(separator: "\n"))
        #expect(ShareMessage.invite(name: "Sam", username: "sam", password: "pw-pw-pw-pw", addresses: none, fallback: "http://10.0.0.2:7474")
            == "Sam, you're in.\ndelune: http://10.0.0.2:7474\nOpen in the app: delune://connect?server=http%3A%2F%2F10.0.0.2%3A7474"
            + "\nUsername: sam\nPassword: pw-pw-pw-pw")
    }

    @Test func inviteLinkOpensTheApp() {
        let link = ShareMessage.connectLink("https://delune.example.com/sub?x=1&y=2")
        #expect(link == "delune://connect?server=https%3A%2F%2Fdelune.example.com%2Fsub%3Fx%3D1%26y%3D2")
        #expect(PairingLink.server(from: link ?? "") == "https://delune.example.com/sub?x=1&y=2")
        #expect(ShareMessage.connectLink("  ") == nil)
    }

    @Test func resetMatchesTheWeb() {
        #expect(ShareMessage.reset(name: "Sam", username: "sam", password: "a-b-c-d-e", addresses: all, fallback: "http://x")
            == "Sam, your password is new.\nNavidrome: https://music.example.com\nUsername: sam\nPassword: a-b-c-d-e")
        #expect(ShareMessage.reset(name: "Sam", username: "sam", password: "a-b-c-d-e", addresses: none, fallback: "http://x")
            .contains("delune: http://x"))
    }
}

@Suite struct PeopleFixtureTests {
    let api = DemoAPI(latency: .zero)

    @Test func peopleDecodeWithRolesAndLimits() async throws {
        let people = try await api.people()
        let maya = try #require(people.people.first { $0.username == "maya" })
        #expect(maya.firstName == "Maya")
        #expect(maya.currentRole == .member)
        #expect(maya.quota?.albumsPerDay == 5)
        #expect(people.defaults?.quota.albumsPerDay == 5)
        #expect(people.people.contains { $0.line == "Not signed in yet" })
        let reset = try await api.resetPassword("maya", password: "typed-in-here")
        #expect(reset.password == "typed-in-here")
        #expect(try await api.serverAddresses().trashDays == 30)
        _ = try await api.setQuota("maya", Quota(albumsPerDay: nil, atOnce: 2))
        _ = try await api.setMemberDefaults(MemberDefaultsUpdate(role: .listener, permissions: nil, quota: .none))
        _ = try await api.invite(Invite(username: "nan", name: "Nan", password: "harbor-velvet-comet"))
    }
}

@Suite struct AuditFixTests {
    @Test func trackTitlesDropTheSoulseekPath() {
        #expect(Format.trackTitle(#"@@music\Mitski\2018 - Be the Cowboy\03 - Lonesome Love.flac"#) == "Lonesome Love")
        #expect(Format.trackTitle("CD 1/01 Song.flac") == "Song")
        #expect(Format.trackTitle("02 Archangel.flac") == "Archangel")
    }

    @Test func wishlistShowsAlbumOverArtist() {
        var item = DemoFixtures.wishlist[0]
        #expect(item.display.title == "Dragon New Mountain I Believe in You")
        #expect(item.display.artist == "Big Thief")
        item.cover = "/api/v1/artwork/image?artist=Burial&album=Untrue+%26+More"
        #expect(item.display.title == "Untrue & More")
        item.cover = "/api/v1/artwork/image?q=Burial+-+Untrue"
        item.query = "Burial - Untrue"
        #expect(item.display.title == "Untrue")
        #expect(item.display.artist == "Burial")
        item.query = "burial untrue"
        #expect(item.display.title == "burial untrue")
        #expect(item.display.artist == nil)
    }
}
