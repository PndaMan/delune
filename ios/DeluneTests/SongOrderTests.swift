import Foundation
import Testing

@testable import Delune

@Suite struct SongOrderTests {
    /// A queued FLAC copy of a song beats a ready MP3 one: quality first, then who's ready.
    @Test func bestQualityComesBeforeReady() {
        var flac = DemoFixtures.candidate(DemoCatalogue.okComputer, sharer: 0)
        var mp3 = DemoFixtures.candidate(DemoCatalogue.okComputer, sharer: 4)
        flac.freeSlot = false
        mp3.freeSlot = true
        let lossy = Quality(codec: .mp3, bitDepth: nil, sampleRate: nil, bitrateKbps: 320, vbr: false)
        mp3.files = mp3.files.map { file in
            var file = file
            if file.audio { file.quality = lossy }
            return file
        }
        let hits = SearchModel.trackHits([mp3, flac], query: "radiohead karma police")
        #expect(hits.count == 2)
        #expect(hits.first?.candidate.id == flac.id)
        #expect(hits.first.map { QualityTier($0.file.quality) >= .lossless } == true)
    }

    private func folder(_ id: String, bits: Int?, kbps: Int? = nil, tracks: Int) -> Candidate {
        var c = DemoFixtures.candidate(DemoCatalogue.okComputer, sharer: 0)
        let q = bits == nil
            ? Quality(codec: .mp3, bitDepth: nil, sampleRate: nil, bitrateKbps: kbps, vbr: false)
            : Quality(codec: .flac, bitDepth: bits, sampleRate: bits! > 16 ? 96_000 : 44_100, bitrateKbps: nil, vbr: false)
        c.id = id
        c.quality = q
        c.qualityRank = QualityTier(q).rawValue * 100 + (bits ?? 0)
        c.audioFiles = tracks
        c.freeSlot = true
        c.queueLength = 0
        c.avgSpeed = 0
        return c
    }

    private func ranked(_ list: [Candidate]) -> [String] {
        list.sorted(by: SearchModel.comparator(.quality, typical: SearchModel.typicalTracks(list))).map(\.id)
    }

    /// Full albums first: a full 16-bit FLAC beats a 24-bit FLAC with 3 of 12 tracks.
    @Test func fullAlbumBeatsHiResFragment() {
        let list = [folder("frag-24", bits: 24, tracks: 3), folder("full-16", bits: 16, tracks: 12),
                    folder("full-16b", bits: 16, tracks: 12)]
        #expect(ranked(list) == ["full-16", "full-16b", "frag-24"])
    }

    /// Complete copies rank by quality.
    @Test func completeCopiesRankByQuality() {
        let list = [folder("mp3", bits: nil, kbps: 320, tracks: 12), folder("cd", bits: 16, tracks: 12),
                    folder("hires", bits: 24, tracks: 12)]
        #expect(ranked(list) == ["hires", "cd", "mp3"])
    }

    private func album(_ tracks: Int) -> ResolvedLink {
        ResolvedLink(provider: "deezer", kind: "album", title: "OK Computer", artist: "Radiohead", album: nil, year: 1997,
                     tracks: (0..<tracks).map { ResolvedTrack(title: "Track \($0)", artist: nil, album: nil, durationSecs: nil) },
                     query: "radiohead ok computer")
    }

    private func ranked(_ list: [Candidate], link: ResolvedLink) -> [String] {
        list.sorted(by: SearchModel.comparator(.quality, full: FullRelease(list, link: link))).map(\.id)
    }

    /// With the album's tracklist, a search of fragments has no complete copy.
    @Test func fragmentsAreNeverComplete() {
        let list = [folder("one", bits: 24, tracks: 1), folder("two", bits: 16, tracks: 2),
                    folder("two-mp3", bits: nil, kbps: 320, tracks: 2), folder("three", bits: nil, kbps: 128, tracks: 3)]
        let full = FullRelease(list, link: album(12))
        #expect(full == FullRelease(tracks: 12, known: true))
        #expect(!list.contains { full.isComplete($0) })
        #expect(list.allSatisfy { FullRelease(list, link: nil).isComplete($0) })
        #expect(ranked(list, link: album(12)) == ["three", "two", "two-mp3", "one"])
    }

    /// 12 of 12 beats 11 of 12, whatever the quality.
    @Test func everyTrackBeatsAllButOne() {
        let list = [folder("hires-11", bits: 24, tracks: 11), folder("cd-12", bits: 16, tracks: 12),
                    folder("hires-11b", bits: 24, tracks: 11)]
        #expect(ranked(list, link: album(12)).first == "cd-12")
    }

    /// Bonus-track editions count as complete.
    @Test func bonusTrackEditionsAreComplete() {
        let list = [folder("standard-16", bits: 16, tracks: 12), folder("deluxe-24", bits: 24, tracks: 15)]
        #expect(FullRelease(list, link: album(12)).isComplete(list[1]))
        #expect(ranked(list, link: album(12)) == ["deluxe-24", "standard-16"])
    }
}
