import Foundation
import Testing

@testable import Delune

/// Search results: complete albums first, then quality.
@Suite struct CandidateOrderTests {
    private func folder(_ id: String, _ codec: Codec, tracks: Int) -> Candidate {
        let lossless = codec == .flac
        let quality = Quality(codec: codec, bitDepth: lossless ? 16 : nil, sampleRate: lossless ? 44_100 : nil,
                              bitrateKbps: lossless ? nil : 320, vbr: false)
        return Candidate(
            id: id, username: id, folder: id, title: id, parent: nil, files: [], audioFiles: tracks, totalBytes: 0,
            durationSecs: nil, quality: quality, qualityLabel: nil, qualityRank: lossless ? 300 : 100,
            mixedQuality: false, hasCover: false, freeSlot: true, avgSpeed: 0, queueLength: 0, peer: nil)
    }

    private func order(_ list: [Candidate]) -> [String] {
        list.sorted(by: SearchModel.comparator(.quality, typical: 10)).map(\.id)
    }

    @Test func aCompleteMP3BeatsAnIncompleteFLAC() {
        #expect(order([folder("flac-9", .flac, tracks: 9), folder("mp3-10", .mp3, tracks: 10)]) == ["mp3-10", "flac-9"])
    }

    @Test func betweenCompleteAlbumsFLACBeatsMP3() {
        #expect(order([folder("mp3-10", .mp3, tracks: 10), folder("flac-12", .flac, tracks: 12)]) == ["flac-12", "mp3-10"])
    }

    @Test func moreTracksBeatFewerWhenBothAreIncomplete() {
        #expect(order([folder("flac-4", .flac, tracks: 4), folder("mp3-8", .mp3, tracks: 8)]) == ["mp3-8", "flac-4"])
    }
}
