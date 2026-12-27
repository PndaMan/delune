# delune for iPhone

A native SwiftUI client for your delune server. iOS 26 or later (Liquid Glass). No third-party code
but [MothKit](https://github.com/PndaMan/moth), which does nothing unless its app is on the same phone and signed by
the same team.

## Install

- **AltStore or SideStore (unsigned).** Add the source
  `https://github.com/PndaMan/delune/releases/download/ios-altstore/altstore-source.json`, or download
  `Delune-unsigned.ipa` from an `ios-v*` release and open it in AltStore/SideStore. Sideloading strips
  the push entitlement, so there are no APNs notifications: the app checks for new notifications in the
  background instead (iOS decides how often) and live while it's open.
- **Signed ad-hoc IPA.** Run *Actions > iOS signed* with `ad-hoc`. Only devices registered in the Apple
  developer account can install it. Push works.
- **TestFlight.** Run *Actions > iOS signed* with `testflight`. Push works.

## Pair

On the server, open the pairing QR code and scan it with the iPhone camera or in the app. It holds
`delune://pair?server=…&code=…`, a one-time code that signs the phone in. You can also type or paste the
server's address (`http://server:7474`); the app then asks for your Navidrome sign-in, unless the server
runs without Navidrome. Plain `http` works on your network and over Tailscale.

## Build

```sh
cd ios
bash scripts/make-icon.sh        # renders docs/assets/logo.svg; needs rsvg-convert (brew install librsvg)
xcodegen generate                # Delune.xcodeproj is generated, never committed
open Delune.xcodeproj
```

The bundle id comes from the `DELUNE_BUNDLE_ID` build setting (default `com.pndaman.delune`).

## Test without a Mac

```sh
docker run --rm -v "$PWD/ios:/ios:ro" -v delune-logic:/build -w /ios swift:6.3-noble \
  swift test --no-parallel --quiet --scratch-path /build
```

`Package.swift` builds the app's logic where the files are and runs `DeluneTests` against it, on any machine
with Docker, in under a minute. A test that needs a real iPhone framework sits behind `#if canImport(...)` and
runs on the Mac only. `Linux/StandIns.swift` covers the few phone things the logic touches (haptics, animation).

## Demo mode

Launch with `-demo` (or the environment variable `DELUNE_DEMO=1`) and the app runs against built-in
fixtures: no server, no network, nothing saved, so a real pairing on the phone is left alone. Covers are
drawn in code. `-demo-screen <name>` opens a screen at launch (`search`, `search-results`, `downloads`,
`review`, `soulseek`, `settings`, `inbox`, `wishlist`, `history`, `diary`, `components`). Xcode previews use the
demo too.

- Every endpoint is a typed method on the `DeluneAPI` protocol (`Delune/API/DeluneAPI.swift`), built on
  one request primitive. `APIClient` answers over HTTP, `DemoAPI` from `Delune/Demo/DemoFixtures.swift`.
- **Adding an endpoint:** add its method to a `DeluneAPI` extension, then a route with realistic data to
  `DemoFixtures.routes`, e.g. `route("GET", "/soulseek/rooms/:name") { .ok(...) }`. `DeluneTests` checks
  that each fixture decodes.
- **Adding a screenshot:** add a case to `DemoScreen`, open it in `Router.openDemoScreen(_:)`, and add its
  name to `SCREENS` in `.github/workflows/ios.yml` and to `ios/screens.json`. If the screen taps something
  for itself, wait with `DemoMode.pause` or `DemoMode.wait`, so the picture waits too.
- CI draws every screen in one run of the app (`DeluneTests/StillsTests.swift`), so a model the whole app
  shares is `@OnePerLaunch static var shared`, not `static let`: each picture then starts with a fresh one.

## Layout

- `App/`: the app, `RootView` and `MainTabs` (the tab bar and sheets), `Router` (deep links).
- `UI/Theme/`: colours (`Palette`), type (`Typography`, IBM Plex Sans from `Resources/Fonts`, OFL),
  radii and spacing (`Metrics`), the `NightSky` background.
- `UI/Components/`: `MoonView`, the top bar (`deluneTopBar`), `CoverArt`, `QualityMark`, `FlatRow`,
  `PageTitle`, `SectionHeader`, `StickyActionButton`, `EmptyState`/`LoadingState`/`ErrorState`,
  `AvatarView`, `glassSheet`.
- `Screens/<Area>/`: one folder per tab or sheet. `API/`, `Connection/`, `Push/`, `Demo/`: the rest.
- `Reports/`: what the app saw lately (`ReportLog`) and sending it to the paired server (`Reports`), for
  *Report a problem* and TestFlight screenshots ([what a report holds](../docs/book/src/use/problem-reports.md)).
  It imports nothing from the rest of the app. Name a new page with `.reportScreen("name")`; a new word in the
  API's paths goes in `APIClient.pathWords`, or it reads `*`.
- `Shared/` (built into the app and the widgets): the widget snapshot and its App Group store, `delune://open`
  links, the widgets' faces and the Identify intent. `Widgets/` is the extension: Home and Lock Screen widgets
  and the Identify control. The app writes the snapshot (`App/WidgetPublisher`); widgets never call the server.
  Refresh (`Shared/RefreshIntent`) runs in the app, woken in the background, so the token never leaves it.

## CI

- `ios.yml` builds an unsigned Release IPA for every change under `ios/` (artifact `Delune-unsigned`).
  Tags `ios-vX.Y.Z` publish a release with the IPA and an AltStore source, never marked "latest" so the
  server's install script keeps finding server releases.
- The `ios-logic` job runs the tests above on Linux first; a broken one stops the run before a Mac starts.
- The `simulator` job (pull requests, pushes to `feat/ios-*`, *Run workflow* with `test`) builds once for the
  iOS 26 simulator, runs the unit tests, and saves a demo-mode picture of each screen as the
  `ios-screenshots` artifact: `<screen>.png`, `<screen>-light.png`, and for the few in `REAL_SCREENS`
  `<screen>-real.png`, photographed from the display with the status bar and keyboard. A pull request
  draws only the screens its files touch (`ios/screens.json`).
- The `pictures` job then puts before and after pictures of the screens that changed in one comment on the pull
  request (`.github/scripts/pictures.py`). "Before" is main's newest picture of the screen, from the nightly run
  or the last merged pull request that drew it, so no second Mac runs. A screen that never looks the same twice
  goes in `TIMED` there.
- `ios-signed.yml` (manual) signs with an App Store Connect API key through automatic signing. It needs
  these repository secrets:

  | Secret | What |
  | --- | --- |
  | `ASC_API_KEY_P8` | Contents of the `.p8` key (App Manager or Admin role) |
  | `ASC_API_KEY_ID` | The key's id |
  | `ASC_API_ISSUER_ID` | The issuer id from App Store Connect > Users and Access > Integrations |
  | `APPLE_TEAM_ID` | The 10-character team id |

  The key is on the runner only while signing and is deleted afterwards. The throwaway development
  certificates automatic signing creates are revoked after each run.

Identify uses ShazamKit. ShazamKit has to be switched on by hand once: Certificates, Identifiers & Profiles >
Identifiers > the app's ID > App Services > ShazamKit. Until then Identify says Shazam isn't switched on.

The widgets read what the app shares through the App Group `group.<bundle id>`. Signing with an API key can't
register a group, so signed CI builds leave it out (`DELUNE_APP_GROUP=NO`) and the widgets say "Open delune".
To turn it on: Identifiers > + > App Groups > `group.com.pndaman.delune`; then on both App IDs
(`com.pndaman.delune` and `com.pndaman.delune.widgets`) tick App Groups, Configure, tick the group, Save. Then set
the repository variable `DELUNE_APP_GROUP` to `YES` (or run iOS signed with `app_group` ticked).

Push needs the server's APNs key for the same bundle id. Debug and `development` builds register for the
sandbox APNs environment, everything else for production.
