# Round 7, colour and contrast: Downloads, Best copies, Wishlist, History, Requests, Playlists, Playlist import, Add music, Sign in, Pairing (2026-12-21)

The rules and tokens are round 7 A's ([colour-tokens.md](colour-tokens.md)): solid inks at 4.5:1, one
accent for the primary action and the current selection, the same state colours everywhere, gold only for
quality. Graded from code first (every state: loading, empty, failed, paused, partial), then web Playwright
shots (phone 390×844 and desktop 1440, blue hour and night, mocked API, 150 ms) and the iOS simulator shots
from CI.

Columns, 1–10: **Contr.** the weakest text that carries meaning; **Accent** how strictly the purple means
"act here" or "selected"; **States** whether ready, busy, warning, failed and quality match every other
screen; **Overall** the full rubric (Verbosity, Hierarchy, Visual polish, Controls, States, Consistency,
Speed). Overall mean over these 20 screens **7.38 → 7.85**.

| Screen | Contr. | Accent | States | Overall | What changed |
|---|---|---|---|---|---|
| Web Downloads | 9→9 | 8→8 | 7→8 | 7.5→7.5 | a ready album still being checked was green; now busy ink until the check is done |
| Web Best copies | 8→9 | 8→8 | 6→8 | 6.5→7.5 | a copy to pick wrapped to 3–4 lines on phones; now two lines, the copy then whose it is, with what's wrong in orange ("track 7 missing", partial); "Get" on phones, "Get this one" wider |
| Web Wishlist | 5→9 | 8→8 | 5→8 | 7→7.5 | a paused row faded to 60% (about 3:1), now tertiary ink with the grey cover; "downloading" was green, now ink |
| Web History | 9→9 | 8→8 | 6→8 | 7→7.5 | "declined" and "stopped" were error red; declined is orange, stopped is plain, only failures are red ("Failed" still lists all three) |
| Web Requests | 9→9 | 8→8 | 5→8 | 7→7.5 | "waiting for approval" was orange though nothing waits on you; now plain. Declined orange, failed red |
| Web Playlists | 9→9 | 5→8 | 6→8 | 7→7.5 | "7 missing" was the accent; now warning orange, the same word as on the playlist |
| Web Playlist | 4→9 | 5→8 | 6→8 | 7→8 | songs you don't have faded to 50% (about 2.4:1), now tertiary ink beside a dimmed cover; "7 missing" orange, not the accent; the download ring is ink, not purple |
| Web Missing | 9→9 | 6→8 | 7→8 | 7.5→8 | the download ring is ink; Get all keeps the accent |
| Web Playlist import | 5→9 | 8→8 | 8→8 | 7.5→8 | an album you have faded to 55%; now tertiary ink and a grey cover beside "In your library" in green |
| Web Add music | 9→9 | 6→8 | 7→8 | 7.5→8 | the folder glyph and the progress bar were purple next to the purple Add; now ink, so Add is the one accent |
| Web Sign in, Pairing | 9→9 | 9→9 | 8→8 | 8→8 | already on the tokens: one filled button, red only for a refusal |
| iOS Downloads | 6→9 | 8→8 | 6→8 | 7.5→8 | the Pause swipe was warning orange and Try someone else sat on the wash (white on #dfe2f0, 1.3:1); both are a new `swipeNeutral` (6.0 and 7.7:1) |
| iOS Best copy sheet | 8→9 | 8→8 | 6→8 | 7.5→8 | a copy to pick could take 5 lines (2 + 3); now two, as on the web, with the problem in orange |
| iOS Wishlist | 5→9 | 8→8 | 5→8 | 7.5→8 | a paused row faded to 55%; now tertiary ink and the grey cover; "downloading" ink, not green; the Pause swipe isn't orange |
| iOS History | 9→9 | 8→8 | 6→8 | 7.5→8 | the same as the web: declined orange, stopped plain |
| iOS Requests | 9→9 | 8→8 | 5→8 | 7.5→8 | pending was orange and approved rows full ink; now plain secondary; declined orange, failed red |
| iOS Playlists, Playlist | 4→9 | 5→8 | 6→8 | 7.5→8 | missing songs faded to 50%, now tertiary ink; "11 missing" orange; a missing album you can get has a green mark, not a purple one (web "Available") |
| iOS Missing | 9→9 | 6→8 | 7→8 | 7.5→8 | free and gettable albums green, not purple; Get keeps the accent |
| iOS Playlist import | 4→9 | 8→8 | 8→8 | 7.5→8 | the subtitle was ink at 85%, the songs line secondary at 85%, owned and unticked rows faded to 50–55%; now secondary and tertiary inks; the tick keeps the accent (selection) |
| iOS Add music, Sign in, Pairing | 9→9 | 9→9 | 8→8 | 8→8 | already on the tokens |

Patterns, and where they come from: neutral progress with colour only once done or failed (Helmarr's job
rows, round 7 A); owned or skipped rows in a quieter ink, never a faded row (Apple Music's greyed tracks);
grey swipe actions for anything that isn't destructive or the row's main action (Mail's "More").

## Decisions taken

- Declined is a warning (orange), not an error: red is for failures and destructive actions only (HIG
  Color, the round 7 rule). History's "Failed" filter still lists failed, stopped and declined.
- A request waiting for approval is plain ink for the person who asked: nothing waits on them. The person
  who approves sees the Approve button instead.
- Stopped downloads are plain, not red: you stopped them.
- The wishlist's "downloading" is ink, like Downloads and History; green is for ready.
- A copy to pick shows the quality and track count on line one, the sharer and what's wrong on line two,
  each truncated. Phones say "Get", wider screens "Get this one" (the accessible name stays the long one).
- A quiet swipe action (Pause, Try someone else) sits on a new solid `swipeNeutral` tone: the wash failed
  under iOS's white labels, and orange meant "warning". `AppearanceTests` checks white on it at 4.5:1.
- Owned albums in Playlist import keep a full-strength cover with the tick (iOS) or a grey one (web), with
  the title in tertiary ink.
- History's filter chips stay ink-filled when on (Apple Music's genre chips): they are a neutral
  selection, and an accent fill would make four purple pills.

## Worst left

1. Field borders (`--input`, iOS `fieldBorder`) are still 14–16% opacity, under 3:1 for a control's edge.
   The token is shared by every field and by `bg-input/30` fills, so it belongs to one change across all
   areas (round 8), not this area alone.
2. iOS Downloads: "Track 9 is cut short" on a ready row is red while "1 track to look at" is orange. Cut
   short is damage, so red follows the table, but two colours on one section reads busy. Round 8 could make
   both a warning until Review confirms the damage.
3. Web Playlist: songs you don't have are tertiary ink, readable but close to the owned rows in blue hour;
   the state glyph on the right carries the difference.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/downloads-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/downloads-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/downloads-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/downloads-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/playlist-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/playlist-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/playlist-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/playlist-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/wishlist-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/wishlist-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/wishlist-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/wishlist-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/addmusic-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/addmusic-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/ios-playlist-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/ios-playlist-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/ios-playlist-import-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/ios-playlist-import-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/ios-requests-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/ios-requests-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/ios-downloads-light-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-b/ios-downloads-light-after.jpg?raw=true) |

Every shot, light and dark, phone 390 and desktop 1440: [pr-assets/ui/round-7-colour-b](https://github.com/PndaMan/delune/tree/pr-assets/ui/round-7-colour-b).
