import ObjectiveC
import XCTest

/// XCUITest waits, before and after every tap, until nothing in the app moves, for up to a minute. A Library page
/// checking for the first time has a turning arrow until it's done, so the tap itself would take as long as the
/// check. Here it waits for the app to have nothing to do, whatever is still turning, and a moment for a page to slide
/// in. `rushing` skips the wait after a tap too, for pages that are timed.
@MainActor
enum Patience {
    static var rushing = false

    private static var ready = false

    /// Hooks XCTest's own wait. If a newer Xcode names it differently, nothing changes and pages are timed late.
    static func prepare() {
        guard !ready else { return }
        ready = true
        let name = NSSelectorFromString("waitForQuiescenceIncludingAnimationsIdle:isPreEvent:")
        guard let process = NSClassFromString("XCUIApplicationProcess"), let method = class_getInstanceMethod(process, name) else {
            print("WALK note: XCTest's wait after a tap has another name in this Xcode, so times include it")
            return
        }
        typealias Wait = @convention(c) (AnyObject, Selector, Bool, Bool) -> Void
        let original = unsafeBitCast(method_getImplementation(method), to: Wait.self)
        let hook: @convention(block) (AnyObject, Bool, Bool) -> Void = { process, animations, before in
            let skip = !before && Thread.isMainThread && MainActor.assumeIsolated { rushing }
            guard !skip else { return }
            original(process, name, false, before)
            if animations { Thread.sleep(forTimeInterval: 0.4) }
        }
        method_setImplementation(method, imp_implementationWithBlock(hook))
    }
}
