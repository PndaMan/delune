import SwiftUI
import Testing
import UIKit

@testable import Delune

/// Where the pictures go; without it nothing is drawn. (Outside the suite, whose own macro can't read it.)
private let stillsFolder = ProcessInfo.processInfo.environment["STILLS_OUT"].map { URL(filePath: $0) }

/// Draws demo screens for review, in the app's own process: each one starts like a launch with
/// `-demo -demo-screen <name>`, in its own window over the app's, and is saved as a PNG once it has
/// settled. Opening the app once per screen took ten times as long.
///
/// It draws what the app's window holds: sheets, alerts, the tab bar and glass, but not the status bar
/// or the keyboard, which belong to the system. REAL_SCREENS in `.github/workflows/ios.yml` are
/// also photographed from the simulator's display, to compare.
///
/// Runs only when the workflow asks for it: STILLS_OUT is the folder, STILLS and STILLS_LIGHT the
/// screens, and DELUNE_DEMO=1 puts the app in its demo (xcodebuild passes on TEST_RUNNER_ variables).
@MainActor
@Suite(.serialized, .enabled(if: stillsFolder != nil)) struct StillsTests {
    private static func names(_ key: String) -> [String] {
        (ProcessInfo.processInfo.environment[key] ?? "").split(separator: " ").map(String.init)
    }

    /// Long enough for the search stream, which finishes in about three seconds.
    private static let limit: Duration = .seconds(7)

    @Test func drawEveryScreen() async throws {
        let folder = try #require(stillsFolder)
        try #require(DemoMode.isOn, "stills need the demo: DELUNE_DEMO=1")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let scene = try #require(await Self.foregroundScene())
        // The app's own window shares the models the screens use, so it goes.
        for window in scene.windows {
            window.rootViewController = UIViewController()
            window.isHidden = true
        }
        // Sheets and pushes land at once.
        UIView.setAnimationsEnabled(false)
        defer { UIView.setAnimationsEnabled(true) }

        let screens = Self.names("STILLS").map { ($0, false) } + Self.names("STILLS_LIGHT").map { ($0, true) }
        #expect(!screens.isEmpty)
        var saves: [Task<Void, any Error>] = []
        var times: [String] = []
        for (screen, light) in screens {
            guard DemoScreen(rawValue: screen) != nil || DemoMode.huntSheets[screen] != nil else {
                Issue.record("\(screen) isn't a DemoScreen")
                continue
            }
            let name = light ? "\(screen)-light" : screen
            let started = ContinuousClock.now
            let (image, settled) = await Self.draw(screen, light: light, in: scene)
            let file = folder.appending(path: "\(name).png")
            let blank = Self.isBlank(image)
            #expect(!blank, "\(name) drew nothing")
            saves.append(Task.detached {
                guard let png = image.pngData() else { throw CocoaError(.fileWriteUnknown) }
                try png.write(to: file)
            })
            let took = started.duration(to: .now) / .seconds(1)
            times.append(String(format: "%.1f s  ", took) + name + (settled ? "" : ", still moving") + (blank ? ", BLANK" : "") + Self.note)
        }
        for save in saves { try await save.value }
        try times.joined(separator: "\n").write(to: folder.appending(path: "times.txt"), atomically: true, encoding: .utf8)
    }

    // MARK: One screen

    private static var note = ""

    private static func draw(_ screen: String, light: Bool, in scene: UIWindowScene) async -> (image: UIImage, settled: Bool) {
        // What a launch does: fresh models, then the screen's own arguments, then the window.
        AppModel.shared.resetData()
        Launch.again()
        DemoDeleted.shared.clear()
        DemoStarted.shared.clear()
        DemoMode.arguments = ["Delune", "-demo", "-demo-screen", screen] + (light ? ["-demo-appearance", "light"] : [])
        Look.shared.apply(DemoMode.appearance)

        let window = UIWindow(windowScene: scene)
        window.rootViewController = UIHostingController(
            rootView: AppRoot(app: .shared, router: .shared).environment(\.scenePhase, .active))
        window.makeKeyAndVisible()
        AppModel.shared.becameActive()

        let t0 = ContinuousClock.now
        note = ""
        let settled = await settle(scene)
        let t1 = ContinuousClock.now
        let image = picture(of: scene, scale: scene.screen.scale)
        note += String(format: " settle %.2f picture %.2f", t0.duration(to: t1) / .seconds(1), t1.duration(to: .now) / .seconds(1))

        // Gone before the next one starts, so its last `onDisappear` can't touch the next one's models.
        window.rootViewController?.dismiss(animated: false)
        window.isHidden = true
        window.rootViewController = nil
        window.windowScene = nil
        try? await Task.sleep(for: .milliseconds(50))
        return (image, settled)
    }

    /// Waits until the demo has nothing left to do and two pictures in a row are the same. A screen
    /// that never stops moving (a spinner, a pulse) is taken a second after the demo is done.
    private static func settle(_ scene: UIWindowScene) async -> Bool {
        let started = ContinuousClock.now
        var quietSince: ContinuousClock.Instant?
        var last: Data?
        while started.duration(to: .now) < limit {
            try? await Task.sleep(for: .milliseconds(60))
            guard DemoMode.waits.quiet(for: .milliseconds(400)) else {
                (quietSince, last) = (nil, nil)
                continue
            }
            let since = quietSince ?? .now
            quietSince = since
            let p0 = ContinuousClock.now
            let now = picture(of: scene, scale: 1).cgImage?.dataProvider?.data as Data?
            note += String(format: " [%.2f %.2f]", started.duration(to: p0) / .seconds(1), p0.duration(to: .now) / .seconds(1))
            if let now, now == last { return true }
            if since.duration(to: .now) > .seconds(1) { return false }
            last = now
        }
        return false
    }

    /// Every window the scene shows, back to front, as the display has them.
    private static func picture(of scene: UIWindowScene, scale: CGFloat) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = scale
        format.opaque = true
        format.preferredRange = .standard
        let windows = scene.windows.filter { !$0.isHidden }.sorted { $0.windowLevel < $1.windowLevel }
        return UIGraphicsImageRenderer(bounds: scene.screen.bounds, format: format).image { _ in
            for window in windows { window.drawHierarchy(in: window.frame, afterScreenUpdates: true) }
        }
    }

    /// One flat colour all over: the window never drew.
    private static func isBlank(_ image: UIImage) -> Bool {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let small = UIGraphicsImageRenderer(size: CGSize(width: 32, height: 64), format: format).image { _ in
            image.draw(in: CGRect(x: 0, y: 0, width: 32, height: 64))
        }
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
