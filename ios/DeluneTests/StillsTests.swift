#if canImport(UIKit)
import SwiftUI
import UIKit
import XCTest

@testable import Delune

/// Draws demo screens for review, in one run of the app: each starts like a launch with
/// `-demo -demo-screen <name>`, in its own window, and is saved as a PNG once it has settled. Opening
/// the app once per screen took about four times as long.
///
/// It draws what the app's window holds (sheets, alerts, the tab bar and glass included), but not the
/// status bar or the keyboard, which belong to the system. REAL_SCREENS in
/// `.github/workflows/ios.yml` are also photographed from the simulator's display, to compare.
///
/// Skipped unless the workflow asks: STILLS_OUT is the folder, STILLS and STILLS_LIGHT the screens
/// (xcodebuild passes on TEST_RUNNER_ variables). An XCTest among Swift Testing suites on purpose:
/// XCTest finishes before they start, so nothing else uses the app while this does.
@MainActor
final class StillsTests: XCTestCase {
    private static func names(_ key: String) -> [String] {
        (ProcessInfo.processInfo.environment[key] ?? "").split(separator: " ").map(String.init)
    }

    func testDrawEveryScreen() async throws {
        guard let out = ProcessInfo.processInfo.environment["STILLS_OUT"] else { throw XCTSkip("No STILLS_OUT") }
        let folder = URL(filePath: out)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let active = await Self.foregroundScene()
        let scene = try XCTUnwrap(active)

        // The app's own window would answer to the same models, so it waits empty. The unit tests that
        // run next get everything back as a launch leaves it.
        let own = scene.windows.map { (window: $0, root: $0.rootViewController) }
        let (look, arguments) = (Look.shared.choice, DemoMode.arguments)
        for (window, _) in own {
            window.rootViewController = UIViewController()
            window.isHidden = true
        }
        DemoMode.pace = 0.15
        // Sheets and pushes land at once.
        UIView.setAnimationsEnabled(false)
        defer {
            Self.launch(arguments, look: look)
            DemoMode.pace = 1
            UIView.setAnimationsEnabled(true)
            for (window, root) in own {
                window.rootViewController = root
                window.isHidden = false
            }
        }

        let screens = Self.names("STILLS").map { ($0, false) } + Self.names("STILLS_LIGHT").map { ($0, true) }
        // The first is slow (fonts, caches), so one is thrown away.
        if let first = screens.first { _ = await Self.draw(first.0, light: first.1, in: scene) }

        var saves: [Task<Void, any Error>] = []
        var times: [String] = []
        for (screen, light) in screens {
            guard DemoScreen(rawValue: screen) != nil || DemoMode.huntSheets[screen] != nil
                    || StatusOptions.parse(screen) != nil else {
                XCTFail("\(screen) isn't a DemoScreen")
                continue
            }
            let name = light ? "\(screen)-light" : screen
            let started = ContinuousClock.now
            var still = await Self.draw(screen, light: light, in: scene)
            var redrawn = 0
            while still.misplaced, redrawn < 3 {
                redrawn += 1
                still = await Self.draw(screen, light: light, in: scene)
            }
            let took = started.duration(to: .now) / .seconds(1)
            let blank = Self.isBlank(still.image)
            XCTAssertFalse(blank, "\(name) drew nothing")
            var notes = [String(format: "%.1f s  ", took) + name]
            if !still.settled { notes.append("still moving") }
            if redrawn > 0 { notes.append("drawn again \(redrawn)×") }
            if still.misplaced { notes.append("its search field never reached the tab bar") }
            if blank { notes.append("blank") }
            times.append(notes.joined(separator: ", "))
            let file = folder.appending(path: "\(name).png")
            saves.append(Task.detached(priority: .utility) {
                guard let png = still.image.pngData() else { throw CocoaError(.fileWriteUnknown) }
                try png.write(to: file)
            })
        }
        for save in saves { try await save.value }
        try times.joined(separator: "\n").write(to: folder.appending(path: "times.txt"), atomically: true, encoding: .utf8)
    }

    // MARK: One screen

    private struct Still {
        let image: UIImage
        let settled: Bool
        var misplaced = false
    }

    /// What opening the app does before its window shows: these arguments, and every model afresh.
    private static func launch(_ arguments: [String], look: AppearanceChoice? = nil) {
        AppModel.shared.resetData()
        DemoDeleted.shared.clear()
        DemoStarted.shared.clear()
        DemoMode.arguments = arguments
        Launch.again()
        Look.shared.apply(look ?? DemoMode.appearance)
    }

    private static func draw(_ screen: String, light: Bool, in scene: UIWindowScene) async -> Still {
        launch(["Delune", "-demo", "-demo-screen", screen] + (light ? ["-demo-appearance", "light"] : []))
        let window = UIWindow(windowScene: scene)
        if DemoMode.largestText { window.traitOverrides.preferredContentSizeCategory = .accessibilityExtraExtraExtraLarge }
        window.rootViewController = UIHostingController(
            rootView: AppRoot(app: .shared, router: .shared).environment(\.scenePhase, .active))
        // A screen called "…-largest" is another one, at the largest text size.
        if screen.hasSuffix("-largest") { window.traitOverrides.preferredContentSizeCategory = .accessibilityExtraExtraExtraLarge }
        window.makeKeyAndVisible()
        AppModel.shared.becameActive()

        var still = await settled(window)

        still.misplaced = searchFieldMissedTheTabBar(window)

        // Gone before the next one starts, so its last `onDisappear` can't touch the next one's models.
        window.endEditing(true)
        window.rootViewController?.dismiss(animated: false)
        window.isHidden = true
        window.rootViewController = nil
        window.windowScene = nil
        try? await Task.sleep(for: .milliseconds(30))
        return still
    }

    /// Search opened, but its field is still at the top of the page instead of in the tab bar. UIKit
    /// misses the move now and then when the tab changes as the window opens; a launch doesn't.
    private static func searchFieldMissedTheTabBar(_ window: UIWindow) -> Bool {
        func field(in view: UIView) -> UIView? {
            view is UISearchTextField ? view : view.subviews.lazy.compactMap(field).first
        }
        guard Router.shared.tab == .search, Router.shared.identify == nil, let field = field(in: window) else { return false }
        return field.convert(field.bounds, to: window).midY < window.bounds.midY
    }

    /// The window once the demo has nothing left to do and two pictures in a row are the same. A
    /// screen that never stops moving (a spinner, a pulse) gives its third.
    private static func settled(_ window: UIWindow) async -> Still {
        let limit = 3.5
        var (spent, calm, tries) = (0.0, 0, 0)
        var last: Data?
        while true {
            let slept = ContinuousClock.now
            try? await Task.sleep(for: .milliseconds(40))
            let tick = slept.duration(to: .now) / .seconds(1)
            // While the main thread is busy the app isn't getting anywhere, so that time doesn't count.
            spent += min(tick, 0.2)
            calm = tick < 0.12 && DemoMode.waits.quiet(for: .milliseconds(200)) ? calm + 1 : 0
            guard calm >= 3 || spent > limit else { continue }

            let image = picture(of: window)
            let data = image.cgImage?.dataProvider?.data as Data?
            tries += 1
            if let data, let last, same(data, last) { return Still(image: image, settled: true) }
            if tries >= 3 { return Still(image: image, settled: false) }
            last = data
        }
    }

    /// Near enough: glass and gradients are dithered, so two pictures of a still screen aren't equal to
    /// the byte. Looks at every 61st byte.
    private static func same(_ a: Data, _ b: Data) -> Bool {
        guard a.count == b.count else { return false }
        return a.withUnsafeBytes { a in
            b.withUnsafeBytes { b in
                var off = 0
                for i in Swift.stride(from: 0, to: a.count, by: 61) where abs(Int(a[i]) - Int(b[i])) > 6 { off += 1 }
                return off < 20
            }
        }
    }

    private static func picture(of window: UIWindow) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = window.screen.scale
        format.opaque = true
        format.preferredRange = .standard
        return UIGraphicsImageRenderer(bounds: window.bounds, format: format).image { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
        }
    }

    /// One flat colour all over: the window never drew.
    private static func isBlank(_ image: UIImage) -> Bool {
        let size = CGSize(width: 32, height: 64)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let small = UIGraphicsImageRenderer(size: size, format: format).image { _ in image.draw(in: CGRect(origin: .zero, size: size)) }
        guard let data = small.cgImage?.dataProvider?.data as Data?, let first = data.first else { return true }
        return data.allSatisfy { abs(Int($0) - Int(first)) < 4 || $0 == 255 }
    }

    private static func foregroundScene() async -> UIWindowScene? {
        for _ in 0..<100 {
            let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            if let scene = scenes.first(where: { $0.activationState == .foregroundActive }) { return scene }
            try? await Task.sleep(for: .milliseconds(100))
        }
        return nil
    }
}
#endif
