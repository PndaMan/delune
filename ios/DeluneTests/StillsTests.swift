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
        DemoMode.pace = 0.25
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
        // TEMP: which way of drawing matches the display, over the screens that didn't always.
        if let refs = ProcessInfo.processInfo.environment["STILLS_REF"] {
            let few = "search-owned-all link-soundcloud search-fixed search-nothing playlist-import search-results-owned search-failed hidden-people search-identified imported-album sharing-settings explore downloads profile release-repeat identify-match".split(separator: " ").map(String.init)
            for variant in ["now", "open-later", "later+no-animation", "later+none+cached", "animated"] {
                Self.variant = variant
                DemoMode.opening = variant == "now" ? nil : .milliseconds(1200)
                UIView.setAnimationsEnabled(variant == "animated")
                for round in 1...2 {
                    for name in few {
                        let started = ContinuousClock.now
                        let still = await Self.draw(name, light: false, in: scene)
                        let took = started.duration(to: .now) / .seconds(1)
                        let off = UIImage(contentsOfFile: "\(refs)/\(name)-real.png").map { Self.off(still.image, $0) } ?? -1
                        times.append(String(format: "TRY %@ %d %@ off %d took %.1f", variant, round, name, off, took) + (still.settled ? "" : " moving") + still.note)
                    }
                }
            }
            Self.variant = "now"
            DemoMode.opening = nil
            UIView.setAnimationsEnabled(false)
            try times.joined(separator: "\n").write(to: folder.appending(path: "tries.txt"), atomically: true, encoding: .utf8)
            return
        }
        for (screen, light) in screens {
            guard DemoScreen(rawValue: screen) != nil || DemoMode.huntSheets[screen] != nil else {
                XCTFail("\(screen) isn't a DemoScreen")
                continue
            }
            let name = light ? "\(screen)-light" : screen
            let started = ContinuousClock.now
            let still = await Self.draw(screen, light: light, in: scene)
            let took = started.duration(to: .now) / .seconds(1)
            let blank = Self.isBlank(still.image)
            XCTAssertFalse(blank, "\(name) drew nothing")
            times.append(String(format: "%.1f s  ", took) + name + (still.settled ? "" : ", still moving") + (blank ? ", BLANK" : "")
                + still.note)
            let file = folder.appending(path: "\(name).png")
            saves.append(Task.detached(priority: .utility) {
                guard let png = still.image.pngData() else { throw CocoaError(.fileWriteUnknown) }
                try png.write(to: file)
            })
        }
        for save in saves { try await save.value }
        try times.joined(separator: "\n").write(to: folder.appending(path: "times.txt"), atomically: true, encoding: .utf8)
    }

    // MARK: TEMP

    private static var variant = "now"

    private static func off(_ a: UIImage, _ b: UIImage) -> Int {
        func cells(_ image: UIImage) -> [UInt8] {
            var data = [UInt8](repeating: 0, count: 100 * 218 * 4)
            let context = CGContext(data: &data, width: 100, height: 218, bitsPerComponent: 8, bytesPerRow: 400,
                                    space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            context.interpolationQuality = .high
            context.draw(image.cgImage!, in: CGRect(x: 0, y: 0, width: 100, height: 218))
            return data
        }
        let (p, q) = (cells(a), cells(b))
        return stride(from: 100 * 17 * 4, to: p.count, by: 4).count { at in (0..<3).contains { abs(Int(p[at + $0]) - Int(q[at + $0])) > 16 } } * 1000 / (100 * 201)
    }

    // MARK: One screen

    private struct Still {
        let image: UIImage
        let settled: Bool
        var note = ""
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
        window.rootViewController = UIHostingController(
            rootView: AppRoot(app: .shared, router: .shared).environment(\.scenePhase, .active)
                .transaction { if variant.contains("no") && variant != "now" { $0.animation = nil; $0.disablesAnimations = true } })
        window.makeKeyAndVisible()
        AppModel.shared.becameActive()

        let still = await settled(window)

        // Gone before the next one starts, so its last `onDisappear` can't touch the next one's models.
        window.endEditing(true)
        window.rootViewController?.dismiss(animated: false)
        window.isHidden = true
        window.rootViewController = nil
        window.windowScene = nil
        try? await Task.sleep(for: .milliseconds(30))
        return still
    }

    /// The window once the demo has nothing left to do and two pictures in a row are the same. A
    /// screen that never stops moving (a spinner, a pulse) gives its third.
    private static func settled(_ window: UIWindow) async -> Still {
        let limit = 3.5
        var (spent, calm, tries) = (0.0, 0, 0)
        var last: Data?
        var note = ""
        while true {
            let slept = ContinuousClock.now
            try? await Task.sleep(for: .milliseconds(40))
            let tick = slept.duration(to: .now) / .seconds(1)
            // While the main thread is busy the app isn't getting anywhere, so that time doesn't count.
            spent += min(tick, 0.2)
            calm = tick < 0.12 && DemoMode.waits.quiet(for: .milliseconds(250)) ? calm + 1 : 0
            guard calm >= 3 || spent > limit else { continue }

            let t = ContinuousClock.now
            let image = picture(of: window)
            let data = image.cgImage?.dataProvider?.data as Data?
            tries += 1
            note += String(format: " [%.2f %.2f]", spent, t.duration(to: .now) / .seconds(1))
            if let data, data == last { return Still(image: image, settled: true, note: note) }
            if tries >= 3 { return Still(image: image, settled: false, note: note) }
            last = data
        }
    }

    private static func picture(of window: UIWindow) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = window.screen.scale
        format.opaque = true
        format.preferredRange = .standard
        return UIGraphicsImageRenderer(bounds: window.bounds, format: format).image { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: !variant.contains("cached"))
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
