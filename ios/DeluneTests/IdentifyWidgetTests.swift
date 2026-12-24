import Foundation
#if canImport(ShazamKit)
    import ShazamKit
#endif
import Testing
#if canImport(WidgetKit)
    import WidgetKit
#endif

@testable import Delune

// MARK: - Widget snapshot store

@Suite struct SnapshotStoreTests {
    private func temporaryStore() throws -> SnapshotStore {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("snapshot-tests-\(UUID().uuidString)", isDirectory: true)
        return SnapshotStore(directory: directory)
    }

    @Test func writesAndReadsBackWithImages() throws {
        let store = try temporaryStore()
        defer { store.clear() }
        var snapshot = WidgetSnapshot.preview
        snapshot.accent = WidgetTone(light: 0x5646D0, dark: 0xAB9DFF)
        snapshot.downloads[0].image = SnapshotStore.key(for: "/api/v1/artwork/image?album=Untrue")
        snapshot.pick?.link = DeluneLink.pick("deezer:302127")
        let jpeg = Data([0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3])

        try store.write(snapshot, images: [snapshot.downloads[0].image!: jpeg])

        #expect(store.read() == snapshot)
        #expect(store.imageData(snapshot.downloads[0].image!) == jpeg)
        #expect(store.images(for: snapshot).count == 1)
    }

    @Test func dropsImagesTheSnapshotNoLongerNames() throws {
        let store = try temporaryStore()
        defer { store.clear() }
        var snapshot = WidgetSnapshot.preview
        let old = SnapshotStore.key(for: "old")
        snapshot.pick?.image = old
        try store.write(snapshot, images: [old: Data([1])])
        #expect(store.hasImage(old))

        snapshot.pick?.image = nil
        try store.write(snapshot)
        #expect(!store.hasImage(old))
    }

    @Test func ignoresOtherVersionsAndNothingWritten() throws {
        let store = try temporaryStore()
        defer { store.clear() }
        #expect(store.read() == nil)
        var snapshot = WidgetSnapshot.preview
        snapshot.version = WidgetSnapshot.currentVersion + 1
        try store.write(snapshot)
        #expect(store.read() == nil)
    }

    @Test func keysAreStableAndCantLeaveTheFolder() {
        let key = SnapshotStore.key(for: "/api/v1/artwork/image?artist=Burial&album=Untrue")
        #expect(key == SnapshotStore.key(for: "/api/v1/artwork/image?artist=Burial&album=Untrue"))
        #expect(key != SnapshotStore.key(for: "/api/v1/artwork/image?artist=Burial&album=Rival Dealer"))
        #expect(SnapshotStore.isSafeKey(key))
        #expect(!SnapshotStore.isSafeKey("../snapshot.json"))
        #expect(!SnapshotStore.isSafeKey("images/x"))
        #expect(!SnapshotStore.isSafeKey(""))
    }

    @Test func leadDownloadIsTheFurthestAlong() {
        var snapshot = WidgetSnapshot.preview
        snapshot.downloads.append(WidgetDownload(id: "c", title: "Kid A", artist: "Radiohead", status: .downloading,
                                                 progress: 0.9, filesDone: 9, filesTotal: 10, image: nil))
        #expect(snapshot.leadDownload?.id == "c")
        snapshot.downloads = snapshot.downloads.filter { $0.status == .queued }
        #expect(snapshot.leadDownload?.id == "b")
    }

    @Test func downloadsCountOnlyTheirTracks() throws {
        let job = try #require(DemoFixtures.downloads.first)
        let item = WidgetDownload(job: job)
        let tracks = job.files.filter { JobDescription.isAudio($0.name) }
        #expect(item.filesTotal == tracks.count)
        #expect(item.filesDone == tracks.filter { $0.status == .done }.count)
        #expect(item.title == Format.albumName(job.title))
    }
}

// MARK: - Links into the app

#if canImport(WidgetKit)
@Suite struct WidgetFallbackTests {
    @Test func entriesAreLinkedUnlessTheBuildHasNoGroup() {
        #expect(SnapshotEntry.preview.linked)
        let entry = SnapshotEntry(date: Date(), snapshot: .signedOut, linked: false)
        #expect(!entry.linked)
        #expect(WidgetMessage.openApp(.systemSmall).text == "Open delune")
    }
}
#endif

@Suite struct WidgetLinkTests {
    @Test func identifyOpensListening() {
        #expect(Destination.from(link: DeluneLink.identify.absoluteString) == .identify)
    }

    @Test func pickLinkOpensThatPick() {
        #expect(Destination.from(link: DeluneLink.pick("deezer:302127").absoluteString) == .pick("deezer:302127"))
        #expect(Destination.from(link: DeluneLink.explore.absoluteString) == .tab(.explore))
    }

    @Test func albumLinkKeepsItsCase() {
        let link = DeluneLink.album(artist: "Japanese Breakfast", title: "Be the Cowboy")
        #expect(Destination.from(link: link.absoluteString) == .album(AlbumHit(title: "Be the Cowboy", artist: "Japanese Breakfast")))
        #expect(Destination.from(link: "delune://open/album") == .tab(.search))
    }

    @Test func widgetsOpenDownloadsAndReview() {
        #expect(Destination.from(link: DeluneLink.downloads.absoluteString) == .tab(.downloads))
        #expect(Destination.from(link: DeluneLink.review.absoluteString) == .review)
    }

    @MainActor @Test func goingAnywhereClosesIdentify() {
        let router = Router()
        router.go(.identify)
        #expect(router.identify?.start == .listen)
        router.go(.tab(.downloads))
        #expect(router.identify == nil)
        router.go(.identify)
        router.search("kate bush")
        #expect(router.identify == nil)
    }
}

// MARK: - Identify

@Suite struct IdentifyTests {
    private let song = IdentifiedSong(
        title: "Running Up That Hill", artist: "Kate Bush", album: "Hounds of Love", year: 1985,
        cover: "https://is1-ssl.mzstatic.com/x/600x600bb.jpg")

    @Test func aMatchGetsItsAlbum() throws {
        let request = try #require(song.huntRequest())
        #expect(request.artist == "Kate Bush")
        #expect(request.album == "Hounds of Love")
        #expect(request.year == 1985)
        #expect(request.cover == song.cover)
        #expect(request.minQuality == .lossless)
        #expect(song.albumHit == AlbumHit(title: "Hounds of Love", artist: "Kate Bush", year: 1985, cover: song.cover))
        #expect(song.albumLine == "Hounds of Love, 1985")
    }

    @Test func withoutAnAlbumItSearchesTheSong() {
        var loose = song
        loose.album = nil
        loose.year = nil
        #expect(loose.huntRequest() == nil)
        #expect(loose.albumHit == nil)
        #expect(loose.albumLine == nil)
        #expect(loose.searchQuery == "Kate Bush Running Up That Hill")
    }

    @Test func catalogueNamesWin() {
        var found = song
        found.album = "Hounds Of Love (2018 Remaster)"
        found.year = nil
        found.adopt(AlbumInfo(title: "Hounds of Love", artist: "Kate Bush", year: 1985, cover: "/api/v1/artwork/x",
                              tracks: [], inLibrary: nil))
        #expect(found.album == "Hounds of Love")
        #expect(found.year == 1985)
        // Shazam's artwork stays.
        #expect(found.cover == song.cover)
    }

    @Test func appleLookupGivesTheAlbum() throws {
        let json = """
        {"resultCount":1,"results":[{"wrapperType":"track","collectionName":"Running Up That Hill (A Deal with God) - Single",
        "releaseDate":"2012-01-01T08:00:00Z","artworkUrl100":"https://is1-ssl.mzstatic.com/a/100x100bb.jpg"}]}
        """
        let found = try #require(AlbumLookup.parse(Data(json.utf8)))
        #expect(found.album == "Running Up That Hill (A Deal with God)")
        #expect(found.year == 2012)
        #expect(found.cover == "https://is1-ssl.mzstatic.com/a/1000x1000bb.jpg")
        #expect(AlbumLookup.parse(Data(#"{"resultCount":0,"results":[]}"#.utf8)) == nil)
        #expect(AlbumLookup.clean("Hounds of Love - EP") == "Hounds of Love")
        #expect(AlbumLookup.clean("Hounds of Love") == "Hounds of Love")
    }

    #if canImport(ShazamKit)
    private func shazam(_ code: SHError.Code, under: NSError? = nil) -> NSError {
        var userInfo: [String: Any] = [:]
        if let under { userInfo[NSUnderlyingErrorKey] = under }
        return NSError(domain: SHErrorDomain, code: code.rawValue, userInfo: userInfo)
    }

    private func url(_ code: Int, _ userInfo: [String: Any] = [:]) -> NSError {
        NSError(domain: NSURLErrorDomain, code: code, userInfo: userInfo)
    }

    @Test func onlyARealRefusalMeansShazamIsntOn() {
        #expect(ShazamListener.problem(shazam(.matchAttemptFailed, under: url(NSURLErrorUserAuthenticationRequired))) == .notSetUp)
        #expect(ShazamListener.problem(shazam(.matchAttemptFailed, under: url(NSURLErrorUserCancelledAuthentication))) == .notSetUp)
        let forbidden = NSError(domain: "SHServerErrorDomain", code: 7, userInfo: ["statusCode": 403])
        #expect(ShazamListener.problem(shazam(.matchAttemptFailed, under: forbidden)) == .notSetUp)
        let entitlement = NSError(domain: NSOSStatusErrorDomain, code: -34018)
        #expect(ShazamListener.problem(shazam(.internalError, under: entitlement)) == .notSetUp)
    }

    @Test func wordsInTheTextDontMeanRefused() {
        // The old check read "token", "developer" and "401" out of the description.
        let wordy = NSError(domain: SHErrorDomain, code: SHError.Code.matchAttemptFailed.rawValue, userInfo: [
            NSLocalizedDescriptionKey: "developer token 401 not permitted",
            NSUnderlyingErrorKey: url(NSURLErrorTimedOut, [NSURLErrorFailingURLStringErrorKey: "https://x/401?token=1"]),
        ])
        #expect(ShazamListener.problem(wordy) == .unreachable)
        #expect(ShazamListener.problem(shazam(.internalError)) == .shazamFailed)
    }

    @Test func shazamCodesMapToWhatHappened() {
        #expect(ShazamListener.problem(shazam(.matchAttemptFailed)) == .unreachable)
        #expect(ShazamListener.problem(shazam(.mediaItemFetchFailed)) == .unreachable)
        for code in [SHError.Code.invalidAudioFormat, .audioDiscontinuity, .signatureInvalid, .signatureDurationInvalid] {
            #expect(ShazamListener.problem(shazam(code)) == .couldntHear)
        }
        #expect(ShazamListener.problem(shazam(.internalError)) == .shazamFailed)
        #expect(ShazamListener.problem(NSError(domain: "Other", code: 1)) == .shazamFailed)
    }

    @Test func noConnectionIsOffline() {
        for code in [NSURLErrorNotConnectedToInternet, NSURLErrorNetworkConnectionLost, NSURLErrorDataNotAllowed] {
            #expect(ShazamListener.problem(shazam(.matchAttemptFailed, under: url(code))) == .offline)
        }
        #expect(ShazamListener.problem(shazam(.matchAttemptFailed, under: url(NSURLErrorCannotFindHost))) == .unreachable)
    }

    @Test func theCodeNamesTheOuterAndInnermostError() {
        let deep = shazam(.matchAttemptFailed, under: NSError(domain: "Middle", code: 5, userInfo: [
            NSUnderlyingErrorKey: url(NSURLErrorNotConnectedToInternet),
        ]))
        let chain = ShazamListener.chain(deep)
        #expect(chain.map(\.domain) == [SHErrorDomain, "Middle", NSURLErrorDomain])
        #expect(ShazamListener.code(chain) == "SHError 202 (NSURLErrorDomain -1009)")
        #expect(ShazamListener.code(ShazamListener.chain(shazam(.signatureDurationInvalid))) == "SHError 201")
    }
    #endif

    @Test func eachProblemHasItsOwnMessage() {
        let all: [IdentifyProblem] = [.microphone, .notSetUp, .offline, .unreachable, .couldntHear, .shazamFailed]
        #expect(Set(all.map(\.message)).count == all.count)
    }

    @MainActor @Test func historyKeepsTheNewestOfEachSong() throws {
        let defaults = try #require(UserDefaults(suiteName: "identify-tests-\(UUID().uuidString)"))
        let history = IdentifyHistory(defaults: defaults)
        history.add(song)
        var again = song
        again.id = "second"
        history.add(again)
        #expect(history.songs.map(\.id) == ["second"])
        // Saved: a fresh history on the same defaults reads it back.
        #expect(IdentifyHistory(defaults: defaults).songs == history.songs)
        history.remove(again)
        #expect(history.songs.isEmpty)
    }

    @Test func daysReadLikeShazam() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let now = try #require(calendar.date(from: DateComponents(year: 2026, month: 12, day: 17, hour: 15)))
        var past = song
        past.identifiedAt = now.addingTimeInterval(-3600)
        #expect(past.dayLabel(now: now, calendar: calendar) == "Today")
        past.identifiedAt = now.addingTimeInterval(-86_400)
        #expect(past.dayLabel(now: now, calendar: calendar) == "Yesterday")
    }
}
