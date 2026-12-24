import XCTest

/// One walk through the app, and what it leaves behind: a screenshot and the UI tree at each step, and how
/// long each wait took. ios/walks/collect.py turns them into the run's summary.
@MainActor
class Walk: XCTestCase {
    var app = XCUIApplication()
    private var steps = 0
    private var timings: [[String: Any]] = []

    /// Opens the app already paired with `server`.
    func open(_ server: WalkServer) {
        Patience.prepare()
        app = XCUIApplication()
        app.launchEnvironment["DELUNE_WALK_SERVER"] = server.base.absoluteString
        app.launchEnvironment["DELUNE_WALK_TOKEN"] = server.token
        app.launch()
        XCTAssertTrue(up(app.buttons["Profile"].firstMatch, 30), "The app didn't open signed in")
        step("opened")
    }

    // MARK: What it leaves

    /// Keeps a screenshot and the UI tree.
    func step(_ name: String) {
        steps += 1
        let label = String(format: "%02d-%@", steps, name.lowercased().replacingOccurrences(of: " ", with: "-"))
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot(), quality: .medium)
        shot.name = label
        shot.lifetime = .keepAlways
        add(shot)
        let tree = XCTAttachment(string: app.debugDescription)
        tree.name = "\(label)-tree"
        tree.lifetime = .keepAlways
        add(tree)
    }

    /// Records how long `what` took, against its budget, and how it ended.
    func record(_ what: String, seconds: TimeInterval, budget: TimeInterval, ended: String) {
        timings.append([
            "walk": name, "what": what, "seconds": (seconds * 10).rounded() / 10, "budget": budget, "ended": ended,
        ])
        print("WALK \(what): \(String(format: "%.1f", seconds)) s of \(Int(budget)) s, \(ended)")
    }

    override func tearDown() async throws {
        if !timings.isEmpty, let data = try? JSONSerialization.data(withJSONObject: timings, options: .prettyPrinted) {
            let file = XCTAttachment(data: data, uniformTypeIdentifier: "public.json")
            file.name = "timings"
            file.lifetime = .keepAlways
            add(file)
        }
    }

    // MARK: Looking

    /// Whether `element` comes up in time. XCTest's own `waitForExistence` always takes a second or more.
    func up(_ element: XCUIElement, _ seconds: TimeInterval) -> Bool {
        let started = Date()
        while !element.exists {
            if Date().timeIntervalSince(started) > seconds { return false }
            Thread.sleep(forTimeInterval: 0.15)
        }
        return true
    }

    /// Anything whose label holds `text`.
    func showing(_ text: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    /// A button by its whole label or the start of it ("Library", or "Duplicates, 45" once it has a count).
    func button(_ label: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label == %@ OR label BEGINSWITH %@", label, "\(label), ")).firstMatch
    }

    /// Whether the page is still working on it: placeholder rows, or a check that's running.
    var busy: Bool {
        app.descendants(matching: .any).matching(NSPredicate(format: "label == 'Loading' OR label == 'Checking'")).firstMatch.exists
    }

    /// Scrolls down until `element` can be tapped.
    func reach(_ element: XCUIElement, swipes: Int = 12) -> Bool {
        for _ in 0..<swipes {
            if element.exists, element.isHittable { return true }
            app.swipeUp(velocity: .slow)
        }
        return element.exists && element.isHittable
    }

    func back() {
        app.navigationBars.buttons.firstMatch.tap()
    }

    /// Waits for `check` for up to `seconds`; how long it took, or nil.
    func wait(_ seconds: TimeInterval, for check: () async throws -> Bool) async rethrows -> TimeInterval? {
        let started = Date()
        while Date().timeIntervalSince(started) < seconds {
            if try await check() { return Date().timeIntervalSince(started) }
            try? await Task.sleep(for: .milliseconds(250))
        }
        return nil
    }

    // MARK: Pages

    enum Ending: String {
        case rows, empty, tryAgain = "said Try again", outdated = "asked for a newer server", stillLoading = "still loading"
        case neverOpened = "never opened"
    }

    /// Taps `row` and waits for the page called `title` to finish, timed from the tap.
    func openPage(_ row: XCUIElement, title: String, empty: String, budget: TimeInterval, timed: Bool = true) async -> Ending {
        let started = Date()
        Patience.rushing = true
        defer { Patience.rushing = false }
        row.tap()
        var ending = Ending.neverOpened
        while Date().timeIntervalSince(started) < budget {
            if app.navigationBars[title].exists {
                ending = .stillLoading
                if app.buttons["Try again"].exists {
                    ending = .tryAgain
                    break
                }
                if !busy {
                    ending = showing("Needs a newer delune server").exists ? .outdated : app.staticTexts[empty].exists ? .empty : .rows
                    break
                }
            }
            try? await Task.sleep(for: .milliseconds(200))
        }
        if timed { record(title, seconds: Date().timeIntervalSince(started), budget: budget, ended: ending.rawValue) }
        return ending
    }

    /// Profile, from the avatar, then its Library page.
    func openLibrary() {
        app.buttons["Profile"].firstMatch.tap()
        let library = button("Library")
        XCTAssertTrue(up(app.navigationBars["Profile"], 10), "Profile didn't open")
        XCTAssertTrue(reach(library), "Profile has no Library row")
        library.tap()
        if !up(app.navigationBars["Library"], 5) {
            // The first tap can land while the list is still gliding, which only stops it.
            step("library-again")
            library.tap()
        }
        XCTAssertTrue(up(app.navigationBars["Library"], 10), "Library didn't open")
    }

    /// Search, with `words` typed.
    func type(_ words: String) {
        let tab = app.tabBars.buttons["Search"].firstMatch
        XCTAssertTrue(up(tab, 10), "No Search tab")
        tab.tap()
        let field = app.searchFields.firstMatch
        if !up(field, 5) { tab.tap() }
        XCTAssertTrue(up(field, 5), "No search field")
        field.tap()
        field.typeText(words)
    }
}
