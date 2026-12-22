# Round 9, interaction and feedback: Downloads, Best copies, Wishlist, History, Requests, Playlists, Playlist import, Add music, Sign in, Pairing (2026-12-22)

Pillar 5 rules and the shared pieces from round 9 A ([feedback.md](feedback.md)): skeletons in the final
layout, spinners only inside controls, Undo instead of "Are you sure?" for anything Undo can cover, silent
success, status inline, haptics with their system meanings, optimistic toggles. Graded from code first, state
by state, then web Playwright shots (phone 390×844, mocked API; loading states shot with a 4 s API so the
placeholder is what shows) and the iOS simulator shots from CI.

Columns, 1–10: **Feedback** the pillar rules over every state; **Overall** the full rubric (Verbosity,
Hierarchy, Visual polish, Controls, States, Consistency, Speed). Feedback mean over these 18 screens
**6.1 → 8.2**; overall **8.0 → 8.3**.

| Screen | Feedback | Overall | What changed |
|---|---|---|---|
| Web Downloads | 5→8.5 | 7.5→8 | Delete opened a red "Delete this download and its files?" strip under the row; now the row goes at once with Undo and the files go when the toast does. Clear finished and Clear failed go with one "Cleared" Undo. Pause and Resume flip the row at once (the button used to sit disabled until the server answered). Loading is the shared skeleton rows at the 56 art size, not a hand-rolled block |
| Web Best copies | 5→8.5 | 7.5→8 | Stopping a hunt that was downloading asked in a strip; now every stop is instant with "Stopped" and Undo, and the copy downloading is only thrown away when the toast goes. The searching mark is the shared `Spinner` (row status) |
| Web Requests | 6→8 | 7.5→8 | Remove goes with Undo; the button no longer greys out while the call runs |
| Web Wishlist | 6→8.5 | 8→8.5 | Remove goes with Undo; Pause, Resume and the quality picker change the row at once and roll back on a refusal; loading and the search wait are skeleton rows in the list's shape, not the moon or grey slabs |
| Web History | 5→8 | 8→8 | a 160 px grey slab stood in for the list; now six album rows at the real height |
| Web Playlists | 6→8 | 8→8 | the grey pills are the shared album rows |
| Web Playlist | 5→8 | 8→8.5 | loading is the page's own shape (back link, mosaic, title, rows) instead of two slabs. Remove asked first, with a Navidrome checkbox in the strip; now Remove is instant with Undo (Navidrome keeps its copy) and only "Remove from Navidrome too", which Undo can't bring back, still asks |
| Web Playlist import | 6→8 | 8→8 | album-row skeletons; Get and Navidrome keep their inline states |
| Web Add music | 8→8 | 8→8 | already right: progress inline in the sheet, Stop, one "Checking N tracks" toast for a result shown elsewhere |
| Web Pair a phone | 6→8 | 8→8 | the QR square was a dashed empty box while the code was made; it breathes now, and stays dashed only if making the code failed |
| Web Sign in | 8→8 | 8→8 | already right: the button's spinner, the reason inline |
| iOS Downloads | 5→8.5 | 8→8.5 | a delete asked "Delete this download and its files?", clear failed asked too; both go at once with Undo (swipe, menu and the job sheet). Pause and Resume flip the row at once and a refusal says why in a toast. Rows get the pressed highlight; opening a hunt no longer buzzes; the job sheet's buttons buzz only on Resume (a download starting under the finger). Loading rows lost their double margin |
| iOS Best copies | 5→8.5 | 8→8.5 | Stop asked when a copy was downloading; now the sheet closes and the row goes with Undo, at once (the 450 ms wait for the sheet to leave is gone). "Get anyway" no longer buzzes |
| iOS Requests | 5→8 | 8→8.5 | Approve showed a bare spinner and dimmed the row until the server answered; now the row turns to Searching at once with the success haptic and rolls back with an error toast. Remove goes with Undo |
| iOS Wishlist | 6→8.5 | 8→8.5 | Remove goes with Undo (the toast shows in the sheet); Pause flips at once with the selection haptic, and a refusal is a toast instead of a silent error |
| iOS History | 7→8 | 8→8 | loading rows on the page margin (were inset twice) |
| iOS Playlists, Playlist | 6→8 | 8→8.5 | Remove asked in a dialog; now it goes at once with Undo (no wait for the pop), and only "Remove from Navidrome too" asks |
| iOS Pairing, Sign in | 7→8 | 8→8 | the scanner's check is the shared `InlineSpinner`, over the camera it belongs to; Sign in already had its button spinner and the success haptic |

## Every state

| Screen | Loading | Empty | Error | Offline | Partial | In progress | Success | Failed |
|---|---|---|---|---|---|---|---|---|
| Downloads | skeleton rows (cover 56) | moon, "Nothing downloading", Find an album | moon, the reason, Try again | live updates fall back to polling; lists keep what they had | per-file states under Show files | ring on the cover, % and bytes inline, speed (iOS) | silent: the row moves to Ready to check | red line in the row, Try someone else, Find another copy |
| Best copies | with Downloads | section hidden | the start's reason inline, Search again | as Downloads | "N copies didn't work out", per copy why | the row's spinner and its words ("searching", "downloading") | the row says Ready; `success` haptic on iOS when it lands | the reason line, Search again, Get anyway |
| Requests | skeleton rows (iOS page) | "No requests" | inline line, Try again | as Downloads | n/a | the status in its colour | silent: status turns green | red status; an Approve refusal rolls back with a toast |
| Wishlist | skeleton rows | moon, "Nothing on the wishlist" | moon, Try again | as Downloads | n/a | "adding" while a wish starts, then where it is | silent | the start's reason under the list (FailedStarts) |
| History | skeleton rows | moon, "Nothing here yet", Find an album | moon, Try again | lists keep what they had | filters | n/a | n/a | rows in red |
| Playlists, Playlist | skeleton rows; the page's header shape | "No playlists yet", Paste a playlist link | moon, Try again | as History | "N missing" in orange | per-album state with ring or spinner | silent | per-album reason |
| Playlist import | album skeletons | "No albums found" | moon, Try again | the call fails into the error | unmatched songs, owned counts | Get's starting row; the Navidrome line's spinner | "Saved to Playlists" with Open (it lands on another page) | FailedLine with Try again |
| Add music | n/a | the drop zone | inline reason | the upload's reason | n/a | progress in the sheet, Stop | one toast, the row in Downloads | inline reason |
| Pair a phone | the QR square breathes | n/a | inline reason, square dashed | the same | n/a | the countdown | the phone signs in | "New code" over the faded QR |
| Sign in, Pairing (iOS) | n/a | n/a | inline line, `error` haptic | the same | n/a | button spinner; scanner spinner | `success` haptic | inline line |

## Decisions taken

- Delete, Clear finished, Clear failed, Stop getting, Remove (wishlist, request, playlist) all act at once
  with Undo for six seconds and the server hears only when the toast goes, so Undo never needs a second call
  and a slip costs nothing, even for a download's files or a hunt's copy in flight (Mail's delete). The
  confirmation stays only for removing a playlist from Navidrome too.
- Clearing many at once is one toast ("Cleared") with one Undo, not a toast per row.
- Pause and Resume (web and iOS), a wish's pause and quality, and iOS Approve are optimistic: the row
  changes at once and a refusal rolls back with an error toast. Approve shows the request as Searching
  straight away, which is what the server does next.
- Deleting from the iOS job sheet or stopping from the hunt sheet closes the sheet and removes the row in
  the same moment, with the toast on the list behind; the old 450 ms wait for the sheet to leave is gone.
- Haptics on this side follow the map: `impact` for a download resuming under the finger, a swipe action, a
  row leaving; `selection` for a wish's pause swipe; nothing for opening a hunt, Pause, Review or Get anyway.
- Web Pause keeps working while a previous Pause is in flight (each tap flips the row), rather than locking.
- Starting a download, a wish, a hunt or a request already showed a starting row at once with the `impact`
  haptic on iOS; nothing changed there.
- `best-copy.tsx` is untouched: open PR #152 edits it, so its two spinners stay in the baseline.

## Worst left

1. Web has no offline banner; lists keep their data and calls fail into toasts (same as area A).
2. Best copies on web (`best-copy.tsx`) keeps its spinners until #152 merges.
3. A failed Clear on iOS puts all the rows back even if the server cleared some; the next refresh corrects it.

## Shots

Web, night, phone 390. Loading states are shot with a 4 s API. iOS shots from CI are linked in the PR.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/downloads-delete-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/downloads-delete-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/hunt-stop-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/hunt-stop-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/history-loading-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/history-loading-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/playlist-loading-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/playlist-loading-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/playlist-remove-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/playlist-remove-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/wishlist-remove-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-b/wishlist-remove-phone-after.jpg?raw=true) |
