# Round 3: downloads and account (2026-12-19)

Mean **6.80 → 6.95** over 31 screens. Graded from code first (every state), then web Playwright shots
(phone 390×844, desktop 1440, mocked API, 150 ms per request). iOS grades for changed screens are
provisional until the PR's CI shots confirm them.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Web Downloads | 6→7 | 7 | 6→7 | 7 | 7 | 6→7 | 6 | 6→7 | Requests one line shorter (no quality, no "Waiting for approval" next to Approve, no "approved by"); first names; Best copies as flat rows, not cards; the lone stop × sits on the row; "Pick a copy" |
| Web Downloads, empty | 8 | 7 | 7 | 8 | 8 | 7 | 7 | 7 | - |
| Web Downloads, offline | 8 | 7 | 7 | 8 | 7 | 7 | 6 | 7 | - |
| Web Add music | 3→7 | 6→7 | 6→7 | 6→7 | 7 | 6→7 | 7 | 6→7 | no four-line description, no "choose them:", no helper under the switch; "Add music"; "Connection lost" |
| Web History | 7 | 7→8 | 6→7 | 7 | 7 | 7 | 6 | 7 | person picker in the title row, as on iPhone; first names |
| Web History, empty | 8 | 7 | 7 | 8 | 8 | 7 | 7 | 7 | - |
| Web Wishlist | 4 | 6 | 5 | 7 | 6 | 6 | 7 | 6 | blocked: #76 touches wishlist-sheet.tsx (paragraph under the title, uppercase "WAITING 1" headers) |
| Web Wishlist, failed | 4 | 6 | 5 | 6 | 3 | 5 | 7 | 5 | blocked: #76; a failed load shows the empty-list sentence instead of an error |
| Web Playlist import | 6→7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | no "Finding the album for each of 15 songs", no "8 albums, 2 already in your library" |
| Web Playlists | 8 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| Web Playlist | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| Web Missing | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| Web Sign in | 5→7 | 7 | 7 | 7 | 7 | 6→7 | 7 | 7 | no "Sign in with your Navidrome account."; footer is iOS's "Checked by Navidrome, never stored" |
| iOS Downloads | 5 | 7 | 7 | 7→8 | 7 | 7→8 | 7 | 7 | a + in the top bar opens Files (it was under ⋯), as web has; request rows shorter |
| iOS Downloads, empty | 8 | 7 | 7 | 8 | 8 | 7 | 7 | 7 | blocked: #74, #76 |
| iOS Downloads, offline | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | blocked: #74, #76 |
| iOS Download sheet | 6 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | blocked: #74, #76 ("434 MB of 434 MB" when done) |
| iOS Hunt, free copy | 7 | 7 | 7 | 5→7 | 7 | 7 | 7 | 7 | Search again is no longer a second primary next to Get |
| iOS Add music | 8 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Add music, failed | 6→7 | 7 | 6→7 | 7 | 7 | 7 | 7 | 7 | "Connection lost" on one line, not a wrapped sentence |
| iOS Wishlist | 5→7 | 7 | 6→7 | 7 | 7 | 7 | 7 | 7 | "No good copy yet" not "2 copies, none good enough yet"; no Lossless mark on every row (hi-res only) |
| iOS Wishlist, failed | 8 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS History | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS History, empty | 8 | 7 | 7 | 8 | 8 | 7 | 7 | 7 | - |
| iOS Requests | 5→7 | 7 | 7 | 7 | 7 | 6→7 | 7 | 7 | no "Waiting for approval" beside Approve, no quality, no "approved by Aidan"; note on one line |
| iOS Playlist import | 4→6 | 7 | 7 | 7 | 7 | 6→7 | 7 | 6→7 | one line under the title; "You have 6 of 10" without the song list; no loading sentence |
| iOS Playlists | 8 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Playlist | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Missing | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Sign in | 6 | 7 | 7 | 7 | 7 | 7 | 8 | 7 | - |
| iOS Pairing | 5→6 | 6 | 6 | 7 | 6 | 7 | 8 | 6→7 | no "Or type its address" label; field says "Server address" |

### Speed

Web, phone, first content in ms (150 ms per request): Downloads 707 → 688, History 698 → 662,
Add music 680 → 700, Playlists 506 → 506. No load paths changed; copy and layout only.

### Changelog

- Requests, web and iOS: no "Waiting for approval" beside Approve, no quality label, no "approved by";
  "Declined by Aidan" stays. Web uses first names and an icon Remove.
  Read `requests-section.tsx`, `Requests.swift`.
- Web Best copies: flat rows instead of cards; the stop × sits on the row instead of alone under it.
  Hunt words on both: "Looking", "Downloading", "Checking", "Pick a copy".
  Read `hunts-section.tsx`, `lib/hunts.ts`, `Models.swift`, `HuntViews.swift`.
- iOS hunt sheet: Search again is a plain glass button when Get or Review is there. Read `HuntViews.swift`.
- Add music: web dialog loses its four-line description, "choose them:" and the switch's helper line;
  "Connection lost" on both. Read `upload-dialog.tsx`, `lib/upload.ts`, `AddMusic.swift`, `Uploader.swift`.
- iOS Wishlist: "No good copy yet", "Downloading"; a quality mark only for hi-res. Read `WishlistView.swift`.
- Playlist import, web and iOS: no loading sentence, no "8 albums, 2 already in your library";
  iOS "You have 6 of 10". Read `playlist-import.tsx`, `PlaylistImportView.swift`.
- Web History: the person picker sits in the title row; first names. Read `history-page.tsx`.
- Web Sign in: no subtitle; "Checked by Navidrome, never stored" as on iOS. Read `sign-in-page.tsx`, `SignInView.swift`.
- iOS Downloads: a + in the top bar opens Files to add music; it was only under ⋯. Web already had one.
  Read `DownloadsView.swift`.
- iOS Pairing: no "Or type its address" label. Read `PairingView.swift`.
- Also read: `downloads-page.tsx`, `playlists-page.tsx`, `saved-playlist.tsx`, `wishlist-sheet.tsx`,
  `HistoryScreen.swift`, `Playlists/*.swift`, `DownloadsView.swift`.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-downloads-account/downloads-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-downloads-account/downloads-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-downloads-account/add-music-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-downloads-account/add-music-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-downloads-account/sign-in-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-downloads-account/sign-in-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-downloads-account/history-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-downloads-account/history-phone-after.jpg?raw=true) |

### Worst left

Web Wishlist and its failed state (blocked by #76: paragraph, uppercase headers, error shown as
empty), iOS Pairing, iOS Downloads (blocked by #74 and #76).
