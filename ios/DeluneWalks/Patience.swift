import ObjectiveC
import XCTest

/// XCUITest waits, after every tap, until nothing in the app moves. A Library page checking for the first time has
/// a turning arrow until it's done, so the tap itself would take as long as the check, and a page that finished in
/// five seconds would be timed at whenever XCUITest next looked. `rushing` skips only the wait after an event.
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
            if !skip { original(process, name, animations, before) }
        }
        method_setImplementation(method, imp_implementationWithBlock(hook))
    }
}
