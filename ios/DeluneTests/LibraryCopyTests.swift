import Foundation
import Testing

@testable import Delune

@Suite struct LibraryCopyTests {
    private let mp3 = Quality(codec: .mp3, bitrateKbps: 320, vbr: false)
    private let cd = Quality(codec: .flac, bitDepth: 16, sampleRate: 44_100, vbr: false)
    private let hiRes = Quality(codec: .flac, bitDepth: 24, sampleRate: 96_000, vbr: false)

    @Test func aCopyRepeatsTheLibraryAtTheSameTierOrBelow() {
        #expect(LibraryCopy.isRepeat(library: cd, chosen: cd))
        #expect(LibraryCopy.isRepeat(library: cd, chosen: mp3))
        #expect(LibraryCopy.isRepeat(library: hiRes, chosen: cd))
        #expect(LibraryCopy.isRepeat(library: mp3, chosen: Quality(codec: .opus, bitrateKbps: 160, vbr: false)))
    }

    @Test func aBetterCopyIsAnUpgrade() {
        #expect(!LibraryCopy.isRepeat(library: mp3, chosen: cd))
        #expect(!LibraryCopy.isRepeat(library: cd, chosen: hiRes))
        #expect(!LibraryCopy.isRepeat(library: mp3, chosen: hiRes))
    }

    @Test func unknownQualityIsNoUpgrade() {
        #expect(LibraryCopy.isRepeat(library: nil, chosen: hiRes))
        #expect(LibraryCopy.isRepeat(library: cd, chosen: nil))
    }

    @Test func confirmsOnlyWhenEveryPickedTrackIsThereAtThisQualityOrBetter() {
        let copy = DemoFixtures.candidate(DemoCatalogue.kidA, sharer: 1) // FLAC 16/44.1
        let hiResCopy = DemoFixtures.candidate(DemoCatalogue.kidA, sharer: 0) // FLAC 24/96
        let whole = DemoFixtures.libraryHolding(artist: "Radiohead", album: "Kid A")
        #expect(whole.quality == cd)
        #expect(LibraryCopy.needsConfirm(whole, candidate: copy, files: copy.audio))
        #expect(!LibraryCopy.needsConfirm(whole, candidate: hiResCopy, files: hiResCopy.audio), "an upgrade")
        #expect(!LibraryCopy.needsConfirm(nil, candidate: copy, files: copy.audio))
        #expect(!LibraryCopy.needsConfirm(LibraryHolding(state: "not-in-library", tracks: []), candidate: copy, files: copy.audio))

        // The library has six of Rounds' tracks, as MP3: a lossless copy of those six is an upgrade,
        // an MP3 of them a repeat, and the rest are missing.
        let rounds = DemoFixtures.libraryHolding(artist: "Four Tet", album: "Rounds")
        let lossless = DemoFixtures.candidate(DemoCatalogue.rounds, sharer: 1)
        let lossy = DemoFixtures.candidate(DemoCatalogue.rounds, sharer: 4)
        #expect(!LibraryCopy.needsConfirm(rounds, candidate: lossless, files: Array(lossless.audio.prefix(6))))
        #expect(LibraryCopy.needsConfirm(rounds, candidate: lossy, files: Array(lossy.audio.prefix(6))))
        #expect(!LibraryCopy.needsConfirm(rounds, candidate: lossy, files: lossy.audio))
    }

    @Test func coverStateFollowsTheTracksTheLibraryHas() {
        let kidA = DemoFixtures.candidate(DemoCatalogue.kidA, sharer: 1)
        let rounds = DemoFixtures.candidate(DemoCatalogue.rounds, sharer: 1)
        #expect(LibraryCopy.state(DemoFixtures.libraryHolding(artist: "Radiohead", album: "Kid A"), audio: kidA.audio) == .inLibrary)
        #expect(LibraryCopy.state(DemoFixtures.libraryHolding(artist: "Four Tet", album: "Rounds"), audio: rounds.audio) == .partial)
        #expect(LibraryCopy.state(nil, audio: kidA.audio) == nil)
    }

    @Test func anOwnedAlbumWhoseFilesNameNoSongIsStillInTheLibrary() {
        let kidA = DemoFixtures.candidate(DemoCatalogue.kidA, sharer: 1)
        // The library has Kid A, but under other song names (or none it can read).
        let renamed = LibraryHolding(state: "in-library", album: "Kid A", artist: "Radiohead",
                                     tracks: [LibraryTrack(title: "Untitled", track: 1, disc: 1)])
        #expect(LibraryCopy.state(renamed, audio: kidA.audio) == .inLibrary)
        #expect(LibraryCopy.state(LibraryHolding(state: "not-in-library", tracks: []), audio: kidA.audio) == nil)
    }

    @Test func aCopyOfAnOwnedAlbumOpensTheLibrarysAlbum() {
        let kidA = DemoFixtures.candidate(DemoCatalogue.kidA, sharer: 1)
        let whole = DemoFixtures.libraryHolding(artist: "Radiohead", album: "Kid A")
        #expect(LibraryCopy.libraryAlbum(whole, audio: kidA.audio) == AlbumHit(title: "Kid A", artist: "Radiohead", year: whole.year, cover: nil))
        // Part of it: the copy adds tracks, so it opens as itself.
        let rounds = DemoFixtures.candidate(DemoCatalogue.rounds, sharer: 1)
        #expect(LibraryCopy.libraryAlbum(DemoFixtures.libraryHolding(artist: "Four Tet", album: "Rounds"), audio: rounds.audio) == nil)
        #expect(LibraryCopy.libraryAlbum(nil, audio: kidA.audio) == nil)
    }

    @Test func theToastSaysOnlyWhatTheLibraryHas() {
        #expect(LibraryCopy.fact(DemoFixtures.libraryHolding(artist: "Radiohead", album: "Kid A")) == "In your library as FLAC 16/44.1")
        #expect(LibraryCopy.fact(LibraryHolding(state: "in-library", tracks: [])) == "In your library")
        #expect(LibraryCopy.fact(nil) == nil)
        #expect(RepeatDownload(album: "Kid A", fact: nil) {}.message == "In your library")
    }

    @Test func gettingAgainIsSentOnlyWhenAsked() throws {
        var request = HuntRequest(artist: "Burial", album: "Untrue")
        let bare = try #require(try JSONSerialization.jsonObject(with: APIClient.encoder.encode(request)) as? [String: Any])
        #expect(bare["again"] == nil)
        request.again = true
        let again = try #require(try JSONSerialization.jsonObject(with: APIClient.encoder.encode(request)) as? [String: Any])
        #expect(again["again"] as? Bool == true)
    }
}
