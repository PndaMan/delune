# delune for iPhone

A native SwiftUI client for your delune server. iOS 17 or later, no third-party code.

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

## CI

- `ios.yml` builds an unsigned Release IPA for every change under `ios/` (artifact `Delune-unsigned`).
  Tags `ios-vX.Y.Z` publish a release with the IPA and an AltStore source, never marked "latest" so the
  server's install script keeps finding server releases. *Run workflow* with `test` also runs the unit tests.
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

Push needs the server's APNs key for the same bundle id. Debug and `development` builds register for the
sandbox APNs environment, everything else for production.
