/// A model the whole app shares, one per launch: `@OnePerLaunch static var shared = Router()`.
///
/// CI draws every demo screen in one process (`StillsTests`), and each has to start where a real
/// launch starts. In debug builds `Launch.again()` has every shared model made afresh the next time
/// it's asked for, so nothing one screen did shows on the next. Release builds make it once and
/// keep it, as a `static let` does.
@MainActor
@propertyWrapper
final class OnePerLaunch<Model: AnyObject> {
    #if DEBUG
    private let make: @MainActor () -> Model
    private var model: Model
    private var launch = Launch.current

    init(wrappedValue make: @autoclosure @escaping @MainActor () -> Model) {
        self.make = make
        model = make()
    }

    var wrappedValue: Model {
        if launch != Launch.current {
            launch = Launch.current
            model = make()
        }
        return model
    }
    #else
    let wrappedValue: Model

    init(wrappedValue: Model) { self.wrappedValue = wrappedValue }
    #endif
}

#if DEBUG
@MainActor
enum Launch {
    private(set) static var current = 0

    /// Every shared model starts over, as if the app had been opened again.
    static func again() { current += 1 }
}
#endif
