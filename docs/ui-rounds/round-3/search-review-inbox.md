# Round 3: Search, Review and Inbox (2026-12-19)

Scope: Inbox, Review (list and detail), the Search family (home, results, release sheet, album,
artist) on web and iOS, and web Album. Mean over these 13 screens **6.52 → 6.69**. Graded from
code first, then web Playwright shots (phone 390×844, desktop 1440, mocked API, 150 ms) and the
CI `ios-screenshots` for the one iOS screen that changed.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| iOS Inbox | 4→7 | 6→7 | 7 | 7 | 7 | 5→7 | 7 | 6→7 | album in bold, one line on what happened ("Ready to review", "Added by Sam"), time on the right; server writes a few words |
| Web Album | 7→8 | 7→8 | 6→7 | 6→8 | 7 | 6→7 | 6 | 6→7 | no card; big cover; Get best copy is the one button, search and keep-complete are icons; "1997, 56 min" |
| Web Search home | 7 | 7 | 6→7 | 7→8 | 7 | 6 | 6 | 7 | Out now is covers only, no button under each; no "Artist" under artist circles |
| Web Search results | 7→8 | 6 | 6 | 7 | 7 | 6 | 6 | 7 | "Filter", "No songs", "No artists", "Hidden" |
| Web Artist | 7 | 7 | 6 | 6→7 | 7 | 6 | 6 | 7 | Follow leads; Search Soulseek is an icon; bigger picture |
| iOS Search home | 5 | 6 | 7 | 7 | 6 | 6 | 7 | 6 | blocked (#67, #74) |
| iOS Search results | 6 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | blocked (#74, #76) |
| iOS Search, nothing found | 7 | 6 | 6 | 7 | 6 | 7 | 7 | 7 | blocked (#74) |
| iOS Release sheet | 6 | 7 | 5 | 7 | 7 | 6 | 7 | 6 | blocked (#74) |
| iOS Album | 7 | 8 | 7 | 7 | 7 | 7 | 6 | 7 | blocked (#74) |
| iOS Artist | 7 | 7 | 7 | 6 | 7 | 7 | 6 | 7 | blocked (#74) |
| iOS Review detail | 5 | 6 | 6 | 7 | 7 | 6 | 7 | 6 | blocked (#74): file name and kHz under every track |
| Web Review | 6 | 7 | 6 | 7 | 7 | 7 | 6 | 7 | blocked (#76) |

## Changelog

- Notifications, server: "Added by sam", "Added", "Asked by maya", "Approved", "Soulseek offline"
  with "For 40 min", and no line under "Soulseek password rejected". Read `review.rs`,
  `requests.rs`, `watchdog.rs`, `notifications.rs`, `diary.rs`, `watch/`. `hunts.rs` is blocked (#76),
  so "All 11 tracks, ready for review" stays.
- iOS Inbox: the album leads in bold with the time on the right; under it one line per kind,
  the same words for every notification of that kind, plus who did it, a request's note or a
  decline's reason. Read `InboxView.swift`, `InboxModel.swift`, `Models.swift`.
- Web notifications: "All quiet" instead of a sentence when empty. Read `notifications-button.tsx`.
- Web Album: no card around the page; a big cover, the artist in the accent colour, "1997, 56 min"
  (the list counts the tracks); Get best copy is the one button, Find on Soulseek and Keep album
  complete are round icons; the bottom bar is gone, so phones no longer hide it under the tab bar.
  "No tracklist" instead of a sentence. Read `music-views.tsx`, `music-pages.tsx`,
  `follow-button.tsx`, `best-copy.tsx`, `bandcamp.tsx`.
- Web Search home: no Get best copy under every Out now cover. Read `home-feed.tsx`, `watch-rows.tsx`.
- Web Search results: "Filter" (not "Filter, -word to exclude"), "No songs", "No artists",
  "Hidden". Read `results/*.tsx`.
- Web Artist: Follow artist first, Search Soulseek as an icon. Read `artist-page.tsx`.
- Follow toasts: "Following Burial", "Keeping Untrue complete".

## Decisions taken

- Follow artist is off the album page; it's on the artist page, one tap away.
- Out now covers open the album sheet, where Get best copy is the primary; no button per cover.
- The iPhone inbox writes its own few words per kind, so older notifications read the same as new ones.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3/ios-inbox-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3/ios-inbox-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3/web-album-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3/web-album-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3/web-album-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3/web-album-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3/web-home-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3/web-home-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3/web-artist-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3/web-artist-phone-after.jpg?raw=true) |

## Worst left

iOS Search home (moon headline, open PRs), iOS Review detail (file name and kHz under every
track, open PR #74), iOS Release sheet (polish 5, open PR #74). The search field's placeholder
is cut off on phones (`search-field.tsx`, open PR #76).
