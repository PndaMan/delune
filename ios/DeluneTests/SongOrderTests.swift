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
}
