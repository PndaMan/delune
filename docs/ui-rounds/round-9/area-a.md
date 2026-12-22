# Round 9, interaction and feedback: Search, Release, Album, Artist, Review, Inbox (2026-12-22)

Pillar 5 rules: something in the final layout at once (skeletons, spinners only inside controls), designed
empty, error and offline states with one title and one action, Undo instead of "Are you sure?" for reversible
actions, silent success, status inline, haptics with their system meanings and never on every tap, optimistic
where safe, motion under 300 ms. This round also built the shared pieces ([feedback.md](feedback.md)) and swapped
the app onto them. Graded from code first, state by state, then web Playwright shots (phone 390×844 and desktop
1440, mocked API; loading states shot with a 4 s API so the placeholder is what shows) and the iOS simulator
shots from CI.

Columns, 1–10: **Feedback** the pillar rules over every state; **Overall** the full rubric (Verbosity,
Hierarchy, Visual polish, Controls, States, Consistency, Speed). Feedback mean over these 12 screens
**6.2 → 8.1**; overall **8.21 → 8.46**.

| Screen | Feedback | Overall | What changed |
|---|---|---|---|
| Web search | 7→8.5 | 8.5→8.5 | the copies' placeholders are the shared skeleton rows (cover, title, detail) instead of a hand-rolled block; Fetch with waits on the button's own spinner; hiding a person's results says so with Undo instead of silently dropping rows |
| Web release | 7→8 | 8.5→8.5 | Hide goes with Undo; the job line's spinner and the Download and Request spinners are the shared `Spinner` (still in the button); pressed looks on every button |
| Web album | 6→8 | 8→8.5 | four grey bars stood in for the tracklist; now numbered rows at the tracks' own height, so nothing jumps. Lyrics load as ragged lines |
| Web artist | 6→8 | 8→8 | the discography placeholder has the tiles' title and year lines, in the real grid |
| Web review | 5→8.5 | 8→8.5 | a lone pulsing moon while loading; now the card's shape (cover, title block, action, tracks). Delete asked "Delete this download and its files?" in a strip; now the card goes at once with Undo for six seconds, and the server deletes when the toast goes (Mail). "Checking every file" shows the tracklist's shape under it. The spectrogram said "Drawing it; long tracks take a few seconds" beside a spinner; now the picture's own frame breathes. Removing a recently imported album goes with Undo |
| Web notifications | 6→8 | 7.5→8 | Clear emptied the list with no way back; now it's instant with Undo, and a live refresh can't bring the rows back while Undo is up |
| iOS release sheet | 7→7.5 | 8.5→8.5 | spinners are `InlineSpinner` in the buttons; toggling tracks keeps its selection haptic |
| iOS album | 6→8 | 8.5→8.5 | the tracklist placeholder is the shared numbered rows; "Find on Soulseek" no longer buzzes (a navigation); track rows get Apple's pressed highlight |
| iOS artist | 6→8 | 8.5→8.5 | the grid placeholder is the shared tiles with title and year lines |
| iOS review (list and detail) | 5→8.5 | 8→8.5 | Delete asked first; now a full swipe or the menu deletes at once with Undo, and the toast shows on top of whatever is open. The detail screen loads as a header skeleton, and the tracklist's shape sits under "Checking every file". The spectrogram's spinner became the frame breathing. Opening an imported album no longer buzzes |
| iOS search | 7→8 | 8.5→8.5 | the filter menu's selection haptic fired on every result count change, so it ticked as results streamed in; now only when a filter moves. Submitting no longer buzzes; result and song rows get the pressed highlight |
| iOS inbox | 6→8.5 | 8→8.5 | Clear and swipe-to-delete go at once with Undo (the server hears when the toast goes; a refresh meanwhile leaves them out); loading is rows, not the moon; opening a notification no longer buzzes; rows get the pressed highlight |

## Every state

| Screen | Loading | Empty | Error | Offline | Partial | In progress | Success |
|---|---|---|---|---|---|---|---|
| Search | skeleton rows under the title and status line | moon, "Nobody is sharing … right now", Keep looking | moon, the reason, Try again | the stream fails into the error state | filters say "No results match these filters" | the moon in the status line fills; count climbs | silent: the rows are the answer |
| Release | none (the data comes with the row) | n/a | inline line under the action | the action's error line | per-track picks | button spinner, then the job's line with Progress | the job line turns into Review |
| Album | header from the tap, numbered skeleton rows | "No tracklist" | moon, Try again | same | n/a | n/a | n/a |
| Artist | photo pending, skeleton tiles | moon, "Nothing found", Search Soulseek anyway | moon, Try again | same | n/a | Download missing button spinner | count in place of the button |
| Review | card skeleton | moon, "Nothing waiting for review", Find an album | moon, Try again; a failed report has its own line and Try again | lists keep what they had | per-track problems inline | "Checking every file" with the tracks' shape; Import button spinner | the card moves to Recently imported; `success` haptic on iOS |
| Inbox | skeleton rows | moon, "All quiet" | moon, Try again | lists keep what they had | n/a | n/a | silent |

## Decisions taken

- Review's Delete and the inbox's Clear and Delete lose their confirmation: they act at once with Undo for six
  seconds and the server only hears when the toast goes, as in Mail. Undo never needs a second call, and leaving
  the page or the app sends what's waiting. A Review download's files leave the disk only after that.
- Toasts: one at a time on iOS (Material, Apple's HUD), up to three on web as before; six seconds with an action.
  A new toast commits the one it replaces.
- iOS toasts sit in each presentation layer (root and every `glassSheet`), not a separate window, so they never
  hide under a sheet and need no pass-through window hacks; plain `.sheet` presentations don't host one.
- `LoadingState` became a skeleton everywhere at once (rows by default), rather than file by file; the moon stays
  for empty and error states.
- The haptic map has five calls; `light()` is kept as an alias for one file an open PR edits.
- Web unfollow is optimistic now, so the follow button never shows a spinner.
- Pressed state on web is a darker step plus the existing 1 px press; no scale animation, so nothing slows a tap.
- The Spotify-style "Following X" toast stays: it says what following does, which the button can't.

## Worst left

1. The web release modal and iOS release sheet have no Undo for a started download (Cancel lives on Downloads).
   Round 10 could put Undo on the start toast where a download starts by mistake.
2. Web has no offline banner of its own; lists keep their data and calls fail into toasts.
3. Plain `.sheet` presentations on iOS (hidden people, a few settings sheets) don't host toasts; an undoable
   action from one shows its toast on the layer below. Use `glassSheet`.

## Shots

Web, night, phone 390 and desktop 1440. Loading states are shot with a 4 s API. iOS shots from CI are linked in
the PR.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/review-loading-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/review-loading-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/review-delete-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/review-delete-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/album-loading-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/album-loading-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/artist-loading-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/artist-loading-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/search-waiting-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/search-waiting-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/inbox-clear-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-a/inbox-clear-desktop-after.jpg?raw=true) |
