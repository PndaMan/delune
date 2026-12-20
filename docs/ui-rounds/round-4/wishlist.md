# Round 4: Wishlist and Pairing (2026-12-20)

Graded from code first (loading, empty, failed, partial, adding), then web Playwright shots (phone
390×844, desktop 1440, mocked API, 150 ms per request). iOS grades are provisional until the PR's
CI `ios-screenshots` confirm them.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Web Wishlist | 4→8 | 6→8 | 5→7 | 7→8 | 6→8 | 6→8 | 7 | 6→8 | no paragraph; sentence-case headers, no counts; one Albums list, found first and paused last; 56 px covers, album over artist; status in a word or two; quality, pause and remove under ⋯ |
| Web Wishlist, failed | 4→8 | 6→8 | 5→7 | 6→8 | 3→8 | 5→8 | 7 | 5→8 | a failed load shows the error and Try again, not the empty sentence |
| Web Wishlist, empty | 5→8 | 6→7 | 5→7 | 7 | 4→8 | 5→8 | 7 | 5→8 | moon and "Nothing on the wishlist"; loading shows the moon, not the empty sentence |
| Web Downloads (job words) | 7→8 | 7 | 7 | 7 | 7 | 7→8 | 6 | 7 | "Ready for review", "Track 3 of 10 from x", "Next up", "Stopped": the iPhone's words |
| iOS Wishlist | 7→8 | 7→8 | 7 | 7 | 7→8 | 7 | 7 | 7→8 | 56 pt covers; downloading first, paused last; "Adding", and why a row didn't go on |
| iOS Wishlist, failed | 8 | 7→8 | 7 | 7→8 | 7→8 | 7 | 7 | 7→8 | the add field steps aside, so the error stands alone |
| iOS Pairing | 6→7 | 6→7 | 6→7 | 7→8 | 6→7 | 7→8 | 8 | 6→7 | moon beside the title, scanner higher; Paste turns into an arrow Connect once there's an address, no second full-width button |

### Speed

Wishlist load paths unchanged (four parallel requests). A failed load waits for the shared retry
policy (two retries) before showing the error.

### Changelog

- `wishlist-sheet.tsx`: layout as above; search failures say "Search is down" and "Nothing for “x”";
  follow rows lose "picked up so far", "checked 2 h ago" and "New tracks go on the wishlist".
- `lib/wishlist-display.ts` (new, tested): album and artist from the cover address or "Artist - Album",
  status words, order.
- `lib/downloads.ts`: `describeJob` in a few words, matching `DownloadsModel.swift`.
- `WishlistView.swift`, `PairingView.swift`.

### Decisions taken

- One Albums list with status per row instead of Waiting, Found and Paused groups.
- Header counts dropped; the rows show them.
- Quality moved into the row's ⋯ as a checked list; the download arrow stays on the row when there is one.
- Web adds still save the query as "Artist Album", so those rows show the query as the title.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-wishlist/wishlist-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-wishlist/wishlist-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-wishlist/wishlist-failed-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-wishlist/wishlist-failed-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-wishlist/wishlist-empty-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-wishlist/wishlist-empty-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-wishlist/wishlist-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-wishlist/wishlist-desktop-after.jpg?raw=true) |

### Worst left

iOS Downloads (`DownloadsModel.swift` job words, held by #105), web follow buttons' "Following artist" pill.
