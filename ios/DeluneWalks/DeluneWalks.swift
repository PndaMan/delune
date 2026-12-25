import XCTest

/// What someone with a big library does, done for real: the app against a real server with 1,500 albums. Each walk
/// fails when a page takes too long, stops at a dead end or gets something wrong. In order, since the first wants
/// a server nobody has asked anything yet.
///
/// The library's special albums are named in ios/walks/library.py.
final class DeluneWalks: Walk {
    private struct Page {
        /// Its row under Library, and its title.
        let title: String
        /// What it says when there's nothing to show.
        let empty: String
        let path: String
        let list: String
        /// Where a row's album name is in the server's answer.
        let field: String
        var kinds: Set<String> = []
        /// Seconds from the tap until it's done, first check of the library included. Roomy: a shared runner can be
        /// three times slower than a home server, and what these are for is pages that take minutes.
        let budget: TimeInterval
    }

    private let pages = [
        Page(title: "Duplicates", empty: "No duplicates", path: "/library/health", list: "findings", field: "album",
             kinds: ["duplicate-album", "duplicate-tracks"], budget: 90),
        Page(title: "Mixed quality", empty: "Every album is one quality", path: "/library/health", list: "findings", field: "album",
             kinds: ["mixed-quality"], budget: 45),
        Page(title: "Split albums", empty: "No split albums", path: "/library/splits", list: "findings", field: "album", budget: 45),
        // It looks every broken album up in the catalogue, spaced out so Deezer doesn't refuse them.
        Page(title: "Tags and covers", empty: "Nothing to fix", path: "/library/tags", list: "findings", field: "album", budget: 75),
        Page(title: "Never played", empty: "Everything gets played", path: "/library/unplayed", list: "albums", field: "album", budget: 30),
        Page(title: "Storage", empty: "Nothing yet", path: "/library/storage", list: "biggest", field: "album", budget: 30),
    ]
    private let upgrades = Page(title: "Upgrades", empty: "Looking through the library", path: "/library/upgrades", list: "albums",
                                field: "title", budget: 20)

    override func setUp() async throws {
        // One bad page doesn't hide the rest.
        continueAfterFailure = true
    }

    /// How tapping each page's first row ended, from walk A for walk C to judge.
    @MainActor private static var rows: [String: String] = [:]

    /// Every Library page opens, finishes in time, and shows what the server found.
    func testA_LibraryPagesOpen() async throws {
        let server = try WalkServer()
        open(server)
        openLibrary()
        step("library")
        for page in pages {
            let row = button(page.title)
            guard up(row, 5), reach(row) else {
                XCTFail("Library has no \(page.title) row")
                continue
            }
            await check(page, row: row, server: server)
            Self.rows[page.title] = await openFirstRow(of: page, server: server)
            backToLibrary()
        }
    }

    /// Upgrades, which lists what the server's slow walk through the library has found so far.
    func testB_UpgradesOpen() async throws {
        let server = try WalkServer()
        let found = try await wait(240) { try await !server.names("/library/upgrades", "albums", "title").isEmpty }
        XCTAssertNotNil(found, "The server found nothing to upgrade in four minutes")
        open(server)
        app.tabBars.buttons["Downloads"].firstMatch.tap()
        let more = app.navigationBars.buttons["More"].firstMatch
        XCTAssertTrue(up(more, 10), "Downloads has no More button")
        more.tap()
        XCTAssertTrue(up(button("Upgrades"), 5), "Downloads' menu has no Upgrades")
        await check(upgrades, row: button("Upgrades"), server: server)
        Self.rows[upgrades.title] = await openFirstRow(of: upgrades, server: server)
    }

    /// The first row of each page opened that album, with its songs. Tapped in walks A and B, while they're there;
    /// apart from them so a dead row and a slow page don't look the same.
    func testC_LibraryRowsOpenTheirAlbum() async throws {
        XCTAssertFalse(Self.rows.isEmpty, "Walks A and B open the rows this one judges: run them too")
        for (page, ending) in Self.rows.sorted(by: { $0.key < $1.key }) {
            XCTAssertEqual(ending, "songs", "Tapping the first album in \(page): \(ending)")
        }
    }

    /// Songs fetched to fill the gaps in an album join it: one album, all nine songs.
    func testD_MissingSongsJoinTheirAlbum() async throws {
        let (artist, album) = ("Marrowby Lanterns", "Harbour Lights Revisited")
        let missing = ["Signal Buoy", "Last Boat Out", "Harbour Lights"]
        let server = try WalkServer()
        let before = try await server.navidromeAlbums(named: album)
        XCTAssertEqual(before.map(\.songs), [6], "The library should start with six of its nine songs")

        open(server)
        type(album)
        guard let hit = suggestion(album, by: artist) else { return }
        hit.tap()
        XCTAssertTrue(up(app.navigationBars[album], 10), "\(album) didn't open")
        step("album")
        for (index, song) in missing.enumerated() {
            let row = app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", song, String(7 + index))).firstMatch
            guard up(row, 10), reach(row) else {
                step("no-\(song)")
                XCTFail("The album page doesn't list \(song)")
                continue
            }
            row.press(forDuration: 1.2)
            let fetch = app.buttons["Fetch with Walker"].firstMatch
            guard up(fetch, 5) else {
                step("no-fetch-\(song)")
                XCTFail("\(song) can't be fetched from its album")
                continue
            }
            if index == 0 { step("song-menu") }
            fetch.tap()
            let started = Date()
            let status = try await landed(song, server)
            record("Fetch \(song)", seconds: Date().timeIntervalSince(started), budget: 40, ended: status)
            XCTAssertEqual(status, "imported", "\(song) didn't reach the library")
        }
        step("fetched")

        var after: [WalkServer.Album] = []
        _ = try await wait(30) {
            after = try await server.navidromeAlbums(named: album)
            return after.reduce(0) { $0 + $1.songs } == 9
        }
        XCTAssertEqual(after.count, 1, "The songs didn't join the album. Navidrome shows \(after)")
        XCTAssertEqual(after.first?.songs, 9, "Navidrome shows \(after)")

        // And in the app: the artist has one album, not two.
        app.buttons[artist].firstMatch.tap()
        XCTAssertTrue(up(showing("in your library"), 15), "The artist's page didn't load")
        step("artist")
        XCTAssertTrue(showing("1 in your library").exists, "The artist's page counts more than one album")
    }

    /// An album found by searching, fetched with the outside downloader, checked and imported.
    func testE_FetchFromSearch() async throws {
        let album = "Glass Meridian"
        let server = try WalkServer()
        open(server)
        type("\(album.lowercased())\n")
        // The search's answer: the album, with what can be done about it.
        XCTAssertTrue(up(app.staticTexts[album].firstMatch, 15), "Search doesn't find \(album)")
        let fetch = app.buttons["Fetch with Walker"].firstMatch
        // There's no Soulseek here, so the downloader is what's left, and it's offered without asking Soulseek again.
        let offered = up(fetch, 20)
        step("search-result")
        guard offered, reach(fetch) else {
            step("no-fetch")
            return XCTFail("Fetch with never came up, and nothing else can get it")
        }
        let started = Date()
        fetch.tap()
        let review = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Ready to review' OR label CONTAINS 'In your library'")).firstMatch
        let ready = up(review, 60)
        record("Fetch \(album)", seconds: Date().timeIntervalSince(started), budget: 60, ended: ready ? review.label : "no answer")
        step("fetched")
        guard ready else { return XCTFail("The fetch never finished on the page that started it") }

        if review.label.contains("Ready to review") {
            review.tap()
            let add = app.buttons["Import"].firstMatch
            XCTAssertTrue(up(add, 20), "Its review can't be imported")
            step("review")
            add.tap()
        }
        var after: [WalkServer.Album] = []
        _ = try await wait(40) {
            after = try await server.navidromeAlbums(named: album)
            return after.first?.songs == 4
        }
        step("imported")
        XCTAssertEqual(after.map(\.songs), [4], "Navidrome shows \(after)")
    }

    /// A song's own page says when its fetch is done, not "Fetching" for ever.
    func testF_SongPageSaysItsFetched() async throws {
        let server = try WalkServer()
        open(server)
        let (artist, album, song) = ("Nadir Inkpen", "Unsent Postcards", "Wish You Weren't")
        type(album)
        guard let hit = suggestion(album, by: artist) else { return }
        hit.tap()
        XCTAssertTrue(up(app.navigationBars[album], 10), "\(album) didn't open")
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", song)).firstMatch
        guard up(row, 10), reach(row) else {
            step("no-song")
            return XCTFail("The album doesn't list \(song)")
        }
        row.tap()
        XCTAssertTrue(up(app.navigationBars[song], 10), "\(song) has no page")
        app.navigationBars.buttons["More"].firstMatch.tap()
        let fetch = app.buttons["Fetch this song with Walker"].firstMatch
        guard up(fetch, 5) else {
            step("no-fetch")
            return XCTFail("The song can't be fetched from its page")
        }
        fetch.tap()
        let ended = try await landed(song, server)
        // Long enough for the page to have heard.
        try await Task.sleep(for: .seconds(8))
        step("song-after")
        XCTAssertFalse(showing("Fetching with Walker").exists, "The fetch is \(ended), and the song's page still says it's fetching")
    }

    /// An album with songs missing, opened from its artist: one is fetched from its own row, Get fetches the rest,
    /// each once, and the album ends whole.
    /// One the library has all of offers nothing, though the catalogue also sells it with bonus songs.
    func testK_GetMissingSongs() async throws {
        let (artist, album, whole) = ("Pell Ottoway", "Tin Roof Weather", "Kitchen Radio")
        let (missing, alone) = (["Low Pressure", "Barometer"], "Puddle Light")
        let server = try WalkServer()
        let before = try await server.navidromeAlbums(named: album)
        XCTAssertEqual(before.map(\.songs), [6], "The library should start with six of its nine songs")

        open(server)
        // The first suggestion is the words as typed; the artist has capitals.
        type(artist.lowercased())
        let hit = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", artist)).firstMatch
        guard up(hit, 30) else { return XCTFail("Search never suggests \(artist)") }
        hit.tap()
        XCTAssertTrue(up(showing("in your library"), 15), "The artist's page didn't load")

        guard openAlbum(whole) else { return }
        XCTAssertTrue(up(songRow("Sign Off", 6), 10), "\(whole) doesn't list its songs")
        // Long enough for the catalogue to have answered, live and deluxe copies included.
        XCTAssertFalse(up(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Get '")).firstMatch, 6),
                       "\(whole) is whole, and its page offers more songs")
        XCTAssertFalse(showing(" of 6 songs").exists || showing(" of 8 songs").exists, "\(whole) is whole, and its page counts songs missing")
        step("whole")
        back()

        guard openAlbum(album) else { return }
        let opened = Date()
        let counted = up(showing("6 of 9 songs"), 15)
        record("Songs missing", seconds: Date().timeIntervalSince(opened), budget: 15, ended: counted ? "counted" : "never")
        step("gaps")
        XCTAssertTrue(counted, "The page doesn't say that three of nine songs are missing")
        for (place, song) in zip([4, 8], missing) {
            XCTAssertTrue(songRow(song, place).exists, "The tracklist doesn't have \(song) in its place")
        }

        // One from its own row. The downloader names another edition, and it still counts here.
        let row = songRow(alone, 6)
        guard app.buttons["Get 3 missing"].firstMatch.exists, reach(row) else { return XCTFail("Nothing gets the missing songs") }
        row.press(forDuration: 1.2)
        let fetch = app.buttons["Fetch with Walker"].firstMatch
        guard up(fetch, 5) else { return XCTFail("\(alone) can't be fetched from its album") }
        fetch.tap()
        let asked = Date()
        let one = up(showing("7 of 9 songs"), 60)
        record("Fetch \(alone)", seconds: Date().timeIntervalSince(asked), budget: 60, ended: one ? "joined" : "never")
        step("one-by-hand")
        XCTAssertTrue(one, "\(alone) was fetched from its row, and the album doesn't count it")

        let get = app.buttons["Get 2 missing"].firstMatch
        for _ in 0..<3 where !(get.exists && get.isHittable) { app.swipeDown() }
        guard up(get, 5) else { return XCTFail("Nothing gets the missing songs") }
        // Twice, as a thumb does.
        get.tap()
        let started = Date()
        if get.exists, get.isHittable { get.tap() }
        step("getting")
        var after: [WalkServer.Album] = []
        let joined = try await wait(90) {
            after = try await server.navidromeAlbums(named: album)
            return after.reduce(0) { $0 + $1.songs } == 9
        }
        record("Get 2 missing", seconds: Date().timeIntervalSince(started), budget: 90, ended: joined == nil ? "\(after)" : "whole")
        XCTAssertEqual(after.count, 1, "The songs didn't join the album. Navidrome shows \(after)")
        XCTAssertEqual(after.first?.songs, 9, "Navidrome shows \(after)")
        // The page hears about it by itself.
        let settled = try await wait(20) { !showing("of 9 songs").exists && !showing("Getting songs").exists }
        step("whole-now")
        XCTAssertNotNil(settled, "The album is whole, and its page still counts songs")
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Get '")).firstMatch.exists, "Get is still there")
        let fetched = try await server.downloads().filter { (missing + [alone]).contains($0.title) }
        XCTAssertEqual(fetched.count, 3, "Three songs, fetched as \(fetched.map(\.title))")
    }

    /// A server that answers 502: every page says so, with Try again, and none loads for ever.
    func testG_FailingServer() async throws {
        open(try WalkServer(.failing))
        openLibrary()
        for page in lit {
            let said = await wait(15) { light(page.title) == .failed }
            XCTAssertNotNil(said, "\(page.title)'s light on a broken server: \(light(page.title))")
        }
        step("failing-lights")
        for page in pages {
            let row = button(page.title)
            guard up(row, 5), reach(row) else { continue }
            let ending = await openPage(row, title: page.title, empty: page.empty, budget: 15)
            step("failing-\(page.title)")
            XCTAssertEqual(ending, .tryAgain, "\(page.title) on a broken server: \(ending.rawValue)")
            backToLibrary()
        }
    }

    /// Three seconds on every answer: slower, never stuck.
    func testH_SlowServer() async throws {
        let server = try WalkServer(.slow)
        open(server)
        openLibrary()
        for page in pages {
            let row = button(page.title)
            guard up(row, 5), reach(row) else { continue }
            await check(page, row: row, server: server, spare: 10)
            backToLibrary()
        }
    }

    /// A server from before the newest endpoints: its Library pages still work, and what it can't do says so.
    func testI_OlderServer() async throws {
        let server = try WalkServer(.older)
        open(server)
        openLibrary()
        // It has lists to count for all but one, which only its own page asks for.
        for page in lit where page.title != "Tags and covers" {
            let found = await settled(page.title, 120)
            XCTAssertNotNil(found, "\(page.title) never says how its check went")
        }
        XCTAssertEqual(light("Tags and covers"), .none)
        XCTAssertFalse(showing("Fix all").exists, "Fix all is offered by a server that can't")
        step("older-lights")
        for page in pages {
            let row = button(page.title)
            guard up(row, 5), reach(row) else { continue }
            await check(page, row: row, server: server)
            backToLibrary()
        }
    }

    /// Library says how each check went without opening one, and the numbers are the server's. An album fixed or ignored
    /// on a check's own page turns its light down by one, and Fix all fixes exactly what it says, with one Undo.
    /// After walk A, which wants the library as it was made.
    func testL_LibraryLights() async throws {
        let server = try WalkServer()
        open(server)
        openLibrary()
        step("lights")
        let started = Date()
        var found: [String: Int] = [:]
        for page in lit {
            let left = max(1, 120 - Date().timeIntervalSince(started))
            found[page.title] = await settled(page.title, left)
            XCTAssertNotNil(found[page.title], "\(page.title) never says how its check went")
        }
        record("Every light", seconds: Date().timeIntervalSince(started), budget: 120, ended: "\(found.count) of \(lit.count)")
        step("settled")
        guard found.count == lit.count else { return }
        for page in lit {
            let rows = try await server.count(page.path, page.list, kinds: page.kinds)
            XCTAssertGreaterThan(rows, 0, "The server found nothing for \(page.title), so this library doesn't test it")
            XCTAssertEqual(found[page.title], rows, "\(page.title)'s light isn't what the server found")
        }
        XCTAssertEqual(found["Tags and covers"], server.untagged, "Tags and covers didn't find every album library.py broke")

        // A light opens its page, with that many albums on it: the longest list, down to its end.
        let untagged = try await server.names("/library/tags", "findings", "album")
        button("Tags and covers").tap()
        XCTAssertTrue(up(app.navigationBars["Tags and covers"], 10), "Tags and covers didn't open")
        let unseen = await scrollPast(untagged)
        step("tags-and-covers")
        XCTAssertEqual(unseen, [], "Tags and covers says \(untagged.count), and doesn't list these")
        backToLibrary()

        // Fixing one, then ignoring one, on its own page.
        let duplicates = found["Duplicates"] ?? 0
        for (choice, confirm) in [("Keep the best", "Move to trash"), ("Ignore", nil)] as [(String, String?)] {
            let before = await settled("Duplicates", 60) ?? 0
            button("Duplicates").tap()
            let more = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'More for'")).firstMatch
            guard up(more, 20) else { return XCTFail("Duplicates lists nothing to fix") }
            more.tap()
            app.buttons[choice].firstMatch.tap()
            if let confirm {
                XCTAssertTrue(up(app.buttons[confirm].firstMatch, 5), "\(choice) didn't ask first")
                app.buttons[confirm].firstMatch.tap()
                XCTAssertTrue(up(app.buttons["Undo"].firstMatch, 30), "\(choice) didn't say it's done")
            }
            backToLibrary()
            let down = await wait(30) { light("Duplicates") == .found(before - 1) }
            step("after-\(choice)")
            XCTAssertNotNil(down, "\(choice) on Duplicates left its light at \(before)")
        }
        let after = try await server.count("/library/health", "findings", kinds: ["duplicate-album", "duplicate-tracks"])
        XCTAssertEqual(after, duplicates - 2, "The server's list and the light went different ways")

        // Everything that can be fixed, in one go.
        let fixAll = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Fix all '")).firstMatch
        guard up(fixAll, 60), let count = Int(fixAll.label.filter(\.isNumber)) else { return XCTFail("There's no Fix all") }
        fixAll.tap()
        XCTAssertTrue(up(showing("Fix \(count) albums?"), 5), "Fix all didn't ask first")
        step("fix-all")
        app.buttons["Fix all"].firstMatch.tap()
        let fixing = Date()
        let counting = NSPredicate(format: "label BEGINSWITH 'Fixing ' AND label ENDSWITH ' of \(count)'")
        XCTAssertTrue(up(app.buttons.matching(counting).firstMatch, 30), "It doesn't say how far Fix all has got")
        step("fixing")
        let done = await wait(180) { showing("Undo Fixed \(count) albums").exists || app.buttons["Undo"].exists }
        record("Fix all \(count)", seconds: Date().timeIntervalSince(fixing), budget: 180, ended: done == nil ? "never" : "done")
        step("fixed")
        let undo = app.buttons["Undo Fixed \(count) albums"].firstMatch
        XCTAssertTrue(up(undo, 10) || reach(undo), "Recent changes has no Undo for all \(count) of them")

        // Read again from the start: they're really fixed, and nothing says it couldn't.
        if light("Duplicates") == .none { app.swipeDown() }
        let again = app.buttons["Check again"].firstMatch
        _ = await wait(90) { again.isEnabled }
        again.tap()
        let reading = await wait(15) { light("Tags and covers") == .checking }
        XCTAssertNotNil(reading, "Check again doesn't start Tags and covers")
        step("checking-again")
        // Everything library.py broke in these three can be fixed, so a tick is the only right answer.
        for page in lit where page.title != "Mixed quality" {
            let left = await settled(page.title, 120)
            XCTAssertEqual(left, 0, "Fix all left some of \(page.title)")
            let rows = try await server.count(page.path, page.list, kinds: page.kinds)
            XCTAssertEqual(left, rows, "\(page.title)'s light isn't what the server found")
        }
        step("checked-again")
        XCTAssertFalse(fixAll.exists, "Fix all is offered with nothing left to fix")
    }

    /// A library with one album: pages say there's nothing, rather than nothing at all.
    func testEmptyLibrary() async throws {
        let server = try WalkServer()
        open(server)
        openLibrary()
        for page in pages where page.title != "Storage" && page.title != "Never played" {
            let row = button(page.title)
            guard up(row, 5), reach(row) else { continue }
            let ending = await openPage(row, title: page.title, empty: page.empty, budget: 15)
            step("empty-\(page.title)")
            XCTAssertEqual(ending, .empty, "\(page.title) with nothing to show: \(ending.rawValue)")
            backToLibrary()
        }
        // And Library itself says so: four ticks, and nothing to fix all of.
        for page in lit {
            let found = await settled(page.title, 30)
            XCTAssertEqual(found, 0, "\(page.title) has no tick on a library with nothing to fix")
        }
        step("ticks")
        XCTAssertFalse(showing("Fix all").exists, "Fix all is offered with nothing to fix")
    }

    // MARK: Steps

    /// The checks with a light on Library.
    private var lit: [Page] { pages.filter { !["Never played", "Storage"].contains($0.title) } }

    private enum Light: Equatable {
        case none, checking, failed, found(Int)
    }

    /// What `title`'s row on Library says about its check: "Duplicates, 45 found".
    private func light(_ title: String) -> Light {
        let row = button(title)
        guard row.exists else { return .none }
        let says = row.label.dropFirst(title.count)
        if says.contains("checking") { return .checking }
        if says.contains("failed") { return .failed }
        if says.contains("nothing to fix") { return .found(0) }
        return Int(says.filter(\.isNumber)).map(Light.found) ?? .none
    }

    /// How many `title`'s light says, once it has stopped reading.
    private func settled(_ title: String, _ seconds: TimeInterval) async -> Int? {
        var last = Light.none
        _ = await wait(seconds) {
            last = light(title)
            if case .found = last { return true }
            return false
        }
        if case .found(let count) = last { return count }
        print("WALK \(title)'s light: \(last)")
        return nil
    }

    /// Scrolls down the page until every one of `titles` has been on it. Those that never were come back.
    private func scrollPast(_ titles: [String]) async -> Set<String> {
        var unseen = Set(titles)
        for _ in 0..<(titles.count / 4 + 4) {
            // Everything on it, in one look: asking for each row by itself takes seconds.
            let shown = app.debugDescription
            unseen = unseen.filter { !shown.contains($0) }
            if unseen.isEmpty { break }
            app.swipeUp()
        }
        return unseen
    }

    /// How long the server's own check took to finish, so a slow page can be told from a slow server.
    private func note(_ page: Page, _ server: WalkServer) async {
        guard let answer = try? await server.get(page.path) as? [String: Any],
              let done = (answer["checked_at"] ?? answer["measured_at"]) as? Double
        else { return }
        print("WALK \(page.title): the server's check was done at \(Date(timeIntervalSince1970: done).formatted(date: .omitted, time: .standard)), now \(Date().formatted(date: .omitted, time: .standard))")
    }

    private func backToLibrary() {
        for _ in 0..<3 {
            if app.navigationBars["Library"].exists { return }
            back()
            if up(app.navigationBars["Library"], 3) { return }
        }
        XCTFail("Back doesn't lead to Library")
    }

    /// The album `title` among what Search suggests, not the row that searches for the words themselves.
    /// Nobody waits long for a suggestion, but a slow one doesn't end the walk.
    private func suggestion(_ title: String, by artist: String) -> XCUIElement? {
        let hit = app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", title, artist)).firstMatch
        let (budget, started) = (6.0, Date())
        let came = up(hit, 30)
        let took = Date().timeIntervalSince(started)
        record("Search suggests \(title)", seconds: took, budget: budget, ended: came ? "suggested" : "nothing")
        if !came || took > budget { step("late-suggestion") }
        XCTAssertTrue(came, "Search never suggests \(title)")
        XCTAssertTrue(!came || took <= budget, "Search took \(Int(took)) s to suggest \(title)")
        return came ? hit : nil
    }

    /// Taps the album called `title` on its artist's page.
    private func openAlbum(_ title: String) -> Bool {
        let tile = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", title)).firstMatch
        guard up(tile, 10), reach(tile) else {
            step("no-\(title)")
            XCTFail("The artist's page doesn't show \(title)")
            return false
        }
        tile.tap()
        XCTAssertTrue(up(app.navigationBars[title], 10), "\(title) didn't open")
        return app.navigationBars[title].exists
    }

    /// A song on an album's page, by its place and title.
    private func songRow(_ title: String, _ place: Int) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", title, String(place))).firstMatch
    }

    /// Opens `page` and holds it to its budget, and to what the server says it found.
    private func check(_ page: Page, row: XCUIElement, server: WalkServer, spare: TimeInterval = 0) async {
        let ending = await openPage(row, title: page.title, empty: page.empty, budget: page.budget + spare)
        step(page.title)
        await note(page, server)
        XCTAssertEqual(ending, .rows, "\(page.title) \(ending.rawValue)")
        guard ending == .rows else { return }
        do {
            let found = try await server.names(page.path, page.list, page.field, kinds: page.kinds)
            XCTAssertFalse(found.isEmpty, "The server found nothing for \(page.title), so this library doesn't test it")
            XCTAssertTrue(found.prefix(5).contains { showing($0).exists }, "\(page.title) doesn't show \(found.prefix(5))")
        } catch {
            XCTFail("Couldn't ask the server about \(page.title): \(error)")
        }
    }

    /// Waits for `song`'s fetch to end, and says how: "imported", "failed", or "ready" when it stays waiting for someone.
    private func landed(_ song: String, _ server: WalkServer) async throws -> String {
        var (status, waiting) = ("never started", 0)
        _ = try await wait(40) {
            status = try await server.downloads().first { $0.title == song }?.status ?? status
            // Ready for a moment is on its way to being imported by itself.
            waiting = status == "ready" ? waiting + 1 : 0
            return status == "imported" || status == "failed" || waiting > 30
        }
        return status
    }

    /// Taps the first album on an open page and waits for its songs.
    private func openFirstRow(of page: Page, server: WalkServer) async -> String {
        guard let first = try? await server.names(page.path, page.list, page.field, kinds: page.kinds).first else { return "the server has no rows" }
        // A row's album is a link; its tick, menu and size are not.
        let row = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS %@ AND (elementType == %d OR elementType == %d)", first,
                                  XCUIElement.ElementType.link.rawValue, XCUIElement.ElementType.button.rawValue)).firstMatch
        guard up(row, 5) else { return "no row for \(first)" }
        let started = Date()
        row.tap()
        // An album's page is up once it lists songs, which open too.
        let left = app.navigationBars[page.title].waitForNonExistence(timeout: 5)
        let loaded = left ? await wait(15) { !busy } != nil : false
        let empty = app.staticTexts["No tracklist"].exists
        let failed = app.buttons["Try again"].exists
        let ending = !left ? "nothing happened" : !loaded ? "still loading" : empty ? "no tracklist" : failed ? "said Try again" : "songs"
        record("\(page.title) row", seconds: Date().timeIntervalSince(started), budget: 15, ended: ending)
        step("\(page.title)-row")
        return ending
    }
}
