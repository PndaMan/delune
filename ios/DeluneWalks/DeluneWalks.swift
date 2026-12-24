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
        /// Its rows open their album.
        var opens = true
        /// Seconds from the tap until it's done, first check of the library included.
        let budget: TimeInterval
    }

    private let pages = [
        Page(title: "Duplicates", empty: "No duplicates", path: "/library/health", list: "findings", field: "album",
             kinds: ["duplicate-album", "duplicate-tracks"], budget: 20),
        Page(title: "Mixed quality", empty: "Every album is one quality", path: "/library/health", list: "findings", field: "album",
             kinds: ["mixed-quality"], opens: false, budget: 10),
        Page(title: "Split albums", empty: "No split albums", path: "/library/splits", list: "findings", field: "album", budget: 20),
        // It looks up to 40 albums up in the catalogue, spaced out so Deezer doesn't refuse them.
        Page(title: "Tags and covers", empty: "Nothing to fix", path: "/library/tags", list: "findings", field: "album", budget: 45),
        Page(title: "Never played", empty: "Everything gets played", path: "/library/unplayed", list: "albums", field: "album", budget: 15),
        Page(title: "Storage", empty: "Nothing yet", path: "/library/storage", list: "biggest", field: "album", budget: 15),
    ]
    private let upgrades = Page(title: "Upgrades", empty: "Looking through the library", path: "/library/upgrades", list: "albums",
                                field: "title", budget: 10)

    override func setUp() async throws {
        // One bad page doesn't hide the rest.
        continueAfterFailure = true
    }

    /// Every Library page opens, finishes in time, and shows what the server found.
    func testA_LibraryPagesOpen() async throws {
        let server = try WalkServer()
        open(server)
        openLibrary()
        step("library")
        for page in pages {
            let row = button(page.title)
            guard row.waitForExistence(timeout: 5), reach(row) else {
                XCTFail("Library has no \(page.title) row")
                continue
            }
            await check(page, row: row, server: server)
            back()
            XCTAssertTrue(app.navigationBars["Library"].waitForExistence(timeout: 5), "Back from \(page.title) isn't Library")
        }
    }

    /// Upgrades, which lists what the server's slow walk through the library has found so far.
    func testB_UpgradesOpen() async throws {
        let server = try WalkServer()
        let found = try await wait(240) { try await !server.names("/library/upgrades", "albums", "title").isEmpty }
        XCTAssertNotNil(found, "The server found nothing to upgrade in four minutes")
        open(server)
        openUpgrades()
        await check(upgrades, row: button("Upgrades"), server: server)
    }

    /// The first row of each page opens that album, with its songs.
    func testC_LibraryRowsOpenTheirAlbum() async throws {
        let server = try WalkServer()
        open(server)
        openUpgrades()
        _ = await openPage(button("Upgrades"), title: "Upgrades", empty: upgrades.empty, budget: upgrades.budget, timed: false)
        await openFirstRow(of: upgrades, server: server)
        // Whatever that opened, start Profile afresh.
        open(server)
        openLibrary()
        for page in pages where page.opens {
            let row = button(page.title)
            guard row.waitForExistence(timeout: 5), reach(row) else { continue }
            _ = await openPage(row, title: page.title, empty: page.empty, budget: page.budget, timed: false)
            await openFirstRow(of: page, server: server)
            for _ in 0..<3 where !app.navigationBars["Library"].exists {
                back()
                _ = app.navigationBars["Library"].waitForExistence(timeout: 2)
            }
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
        let hit = suggestion(album, by: artist)
        guard hit.waitForExistence(timeout: 10) else {
            step("no-album")
            return XCTFail("Search doesn't find \(album)")
        }
        hit.tap()
        XCTAssertTrue(app.navigationBars[album].waitForExistence(timeout: 10), "\(album) didn't open")
        step("album")
        for (index, song) in missing.enumerated() {
            let row = app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", song, String(7 + index))).firstMatch
            guard row.waitForExistence(timeout: 10), reach(row) else {
                step("no-\(song)")
                XCTFail("The album page doesn't list \(song)")
                continue
            }
            row.press(forDuration: 1.2)
            let fetch = app.buttons["Fetch with Walker"].firstMatch
            guard fetch.waitForExistence(timeout: 5) else {
                step("no-fetch-\(song)")
                XCTFail("\(song) can't be fetched from its album")
                continue
            }
            if index == 0 { step("song-menu") }
            fetch.tap()
            // Imported, or stopped with something to say.
            var status = "never started"
            let took = try await wait(40) {
                status = try await server.downloads().first { $0.title == song }?.status ?? status
                return status == "imported" || status == "failed"
            }
            record("Fetch \(song)", seconds: took ?? 40, budget: 40, ended: status)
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
        XCTAssertTrue(showing("in your library").waitForExistence(timeout: 15), "The artist's page didn't load")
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
        XCTAssertTrue(app.staticTexts[album].firstMatch.waitForExistence(timeout: 15), "Search doesn't find \(album)")
        let fetch = app.buttons["Fetch with Walker"].firstMatch
        let best = app.buttons["Get best copy"].firstMatch
        XCTAssertTrue(fetch.waitForExistence(timeout: 8) || best.waitForExistence(timeout: 2), "Nothing gets it from here")
        step("search-result")
        // There's no Soulseek here, so Get best copy finds nothing and the downloader is what's left.
        if !fetch.exists, best.exists { best.tap() }
        guard fetch.waitForExistence(timeout: 20), reach(fetch) else {
            step("no-fetch")
            return XCTFail("Fetch with never came up, and nothing else can get it")
        }
        let started = Date()
        fetch.tap()
        let review = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Ready to review' OR label CONTAINS 'In your library'")).firstMatch
        let ready = review.waitForExistence(timeout: 60)
        record("Fetch \(album)", seconds: Date().timeIntervalSince(started), budget: 60, ended: ready ? review.label : "no answer")
        step("fetched")
        guard ready else { return XCTFail("The fetch never finished on the page that started it") }

        if review.label.contains("Ready to review") {
            review.tap()
            let add = app.buttons["Import"].firstMatch
            XCTAssertTrue(add.waitForExistence(timeout: 20), "Its review can't be imported")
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
        let hit = suggestion(album, by: artist)
        guard hit.waitForExistence(timeout: 10) else { return XCTFail("Search doesn't find \(album)") }
        hit.tap()
        XCTAssertTrue(app.navigationBars[album].waitForExistence(timeout: 10), "\(album) didn't open")
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", song)).firstMatch
        guard row.waitForExistence(timeout: 10), reach(row) else {
            step("no-song")
            return XCTFail("The album doesn't list \(song)")
        }
        row.tap()
        XCTAssertTrue(app.navigationBars[song].waitForExistence(timeout: 10), "\(song) has no page")
        app.navigationBars.buttons["More"].firstMatch.tap()
        let fetch = app.buttons["Fetch this song with Walker"].firstMatch
        guard fetch.waitForExistence(timeout: 5) else {
            step("no-fetch")
            return XCTFail("The song can't be fetched from its page")
        }
        fetch.tap()
        let going = showing("Fetching with Walker")
        _ = going.waitForExistence(timeout: 5)
        let ended = try await wait(60) {
            let status = try await server.downloads().first { $0.title == song }?.status
            return status == "imported" || status == "failed" || status == "ready"
        }
        XCTAssertNotNil(ended, "The fetch never ended on the server")
        let said = await wait(10) { !going.exists }
        step("song-after")
        XCTAssertNotNil(said, "The fetch ended, and the song's page still says it's fetching")
    }

    /// A server that answers 502: every page says so, with Try again, and none loads for ever.
    func testG_FailingServer() async throws {
        open(try WalkServer(.failing))
        openLibrary()
        for page in pages {
            let row = button(page.title)
            guard row.waitForExistence(timeout: 5), reach(row) else { continue }
            let ending = await openPage(row, title: page.title, empty: page.empty, budget: 15)
            step("failing-\(page.title)")
            XCTAssertEqual(ending, .tryAgain, "\(page.title) on a broken server: \(ending.rawValue)")
            back()
            _ = app.navigationBars["Library"].waitForExistence(timeout: 5)
        }
    }

    /// Three seconds on every answer: slower, never stuck.
    func testH_SlowServer() async throws {
        let server = try WalkServer(.slow)
        open(server)
        openLibrary()
        for page in pages {
            let row = button(page.title)
            guard row.waitForExistence(timeout: 5), reach(row) else { continue }
            await check(page, row: row, server: server, spare: 10)
            back()
            _ = app.navigationBars["Library"].waitForExistence(timeout: 5)
        }
    }

    /// A server from before the newest endpoints: its Library pages still work, and what it can't do says so.
    func testI_OlderServer() async throws {
        let server = try WalkServer(.older)
        open(server)
        openLibrary()
        for page in pages {
            let row = button(page.title)
            guard row.waitForExistence(timeout: 5), reach(row) else { continue }
            await check(page, row: row, server: server)
            back()
            _ = app.navigationBars["Library"].waitForExistence(timeout: 5)
        }
    }

    /// A library with one album: pages say there's nothing, rather than nothing at all.
    func testEmptyLibrary() async throws {
        let server = try WalkServer()
        open(server)
        openLibrary()
        for page in pages where page.title != "Storage" && page.title != "Never played" {
            let row = button(page.title)
            guard row.waitForExistence(timeout: 5), reach(row) else { continue }
            let ending = await openPage(row, title: page.title, empty: page.empty, budget: 15)
            step("empty-\(page.title)")
            XCTAssertEqual(ending, .empty, "\(page.title) with nothing to show: \(ending.rawValue)")
            back()
            _ = app.navigationBars["Library"].waitForExistence(timeout: 5)
        }
    }

    // MARK: Steps

    /// The album `title` among what Search suggests, not the row that searches for the words themselves.
    private func suggestion(_ title: String, by artist: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", title, artist)).firstMatch
    }

    /// Opens `page` and holds it to its budget, and to what the server says it found.
    private func check(_ page: Page, row: XCUIElement, server: WalkServer, spare: TimeInterval = 0) async {
        let ending = await openPage(row, title: page.title, empty: page.empty, budget: page.budget + spare)
        step(page.title)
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

    private func openUpgrades() {
        app.tabBars.buttons["Downloads"].firstMatch.tap()
        let more = app.navigationBars.buttons["More"].firstMatch
        XCTAssertTrue(more.waitForExistence(timeout: 10), "Downloads has no More button")
        more.tap()
        XCTAssertTrue(button("Upgrades").waitForExistence(timeout: 5), "Downloads' menu has no Upgrades")
    }

    /// Taps the first album on an open page and waits for its songs.
    private func openFirstRow(of page: Page, server: WalkServer) async {
        guard let first = try? await server.names(page.path, page.list, page.field, kinds: page.kinds).first else { return }
        // A row's album is a link; its tick, menu and size are not.
        let row = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS %@ AND (elementType == %d OR elementType == %d)", first,
                                  XCUIElement.ElementType.link.rawValue, XCUIElement.ElementType.button.rawValue)).firstMatch
        guard row.waitForExistence(timeout: 5) else { return XCTFail("\(page.title) has no row for \(first)") }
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
        XCTAssertEqual(ending, "songs", "Tapping \(first) in \(page.title): \(ending)")
    }
}
