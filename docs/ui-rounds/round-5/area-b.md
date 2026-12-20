# Round 5, hierarchy and layout: area B (2026-12-20)

Pillar 1 rules (research.md): one focal point, at most one filled action per screen, flat rows
rather than cards, one leading edge, a clear order. Scope: Downloads, Requests, Wishlist, History,
Playlists (list, playlist, missing), Playlist import, Add music, Sign in and Pairing, on web and iOS.
Graded from code first (loading, empty, error, partial, someone else's), then web Playwright shots
(phone 390×844, desktop 1440, mocked API, 150 ms) and the CI `ios-screenshots`.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Web Downloads | 7 | 7→8 | 6→7 | 6→8 | 7 | 7→8 | 6 | 7→7 | Ready to check leads, then Requests, Best copies, On the way, Failed (the iPhone's order); progress is a ring over the cover, no bar under every row; one control per row (Review, or Pause/Resume), the rest under ⋯; no filled button per row |
| Web Requests | 7 | 7→8 | 7 | 7 | 7 | 6→8 | 7 | 7 | Approve outlined, not filled; same section header as the rest of the page |
| Web Best copies | 7 | 7→8 | 7 | 7 | 7 | 6→8 | 7 | 7 | Get and Get this one outlined; same section header |
| Web Wishlist | 8 | 8 | 7 | 8 | 8 | 6→8 | 7 | 7→8 | albums added from search show the album over its artist, not "Artist Album" (the #112 leftover) |
| Web History | 7 | 7→8 | 6→7 | 7 | 7 | 7→8 | 6 | 7 | flat rows on hairlines, no hover cards; album over artist; the date on phones too, day and month only |
| Web Playlists | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| Web Playlist | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | rows on the page's leading edge |
| Web Playlist, missing | 7 | 6→8 | 6→7 | 6→8 | 7 | 6→8 | 7 | 7→8 | Get all is the one filled button, each row's Get outlined (it was the reverse); copies to pick are flat rows, not a box; one leading edge |
| Web Playlist import | 7 | 7 | 7 | 7 | 7 | 7→8 | 7 | 7 | one leading edge; "Make it a Navidrome playlist?" Yes outlined, so Get all stays the only filled button |
| Web Sign in | 8 | 7→8 | 7 | 7 | 7 | 7→8 | 8 | 7→8 | the error is a red line with an icon, not a boxed alert (as on iOS) |
| Web Add music, Pairing | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Downloads | 7→8 | 7→8 | 7 | 7→8 | 7 | 7→8 | 7 | 7→8 | no filled button per row (Review, Get, Try again are glass); failed jobs say the file's reason or "2 files failed", as web's `describeJob` |
| iOS Requests | 7 | 7→8 | 7 | 7 | 7 | 7→8 | 7 | 7 | Approve on each row is glass, not filled |
| iOS Wishlist | 8 | 8 | 7 | 7 | 8 | 7→8 | 7 | 7→8 | old "Artist Album" rows read album over artist, from the server's names |
| iOS History | 7 | 7→8 | 7 | 7 | 7 | 7→8 | 7 | 7 | album over artist on two lines, 56 pt covers like every other list |
| iOS Playlists, Playlist | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Missing | 7 | 6→8 | 7 | 6→8 | 7 | 7→8 | 7 | 7→8 | Get all filled, each row's Get glass (it was the reverse) |
| iOS Add music | 7 | 7→8 | 7 | 7 | 7 | 7 | 7 | 7 | Try again on the upload row is glass |
| iOS Sign in, Pairing | 7 | 7 | 7 | 7 | 7 | 7 | 8 | 7 | - (one filled button each already) |
| iOS Playlist import | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | blocked: open PR #114 touches `PlaylistImportView.swift` |

## Wishlist names

Albums added from the wishlist's search were saved as one "Artist Album" query, so their rows
showed the whole string as the title. Wishlist items now keep `artist` and `album` apart:

- Web sends both with an album from search (`wishlist-sheet.tsx`); automation sends them for
  followed artists, kept-complete albums and quality upgrades (`automation.rs`); approved requests
  pass the artist on.
- Existing rows: the server names them on read when the query says where the artist ends
  ("Artist - Album", the stored artist, or the best copy's artist folder), and once at startup it
  asks Deezer for any it still can't tell, keeping only an album whose artist and title make up
  the query exactly (`wishlist::name_old_items`). Anything else stays as typed.
- Web and iOS show `album` over `artist` when they're there, and fall back to the old reading.

## Borrowed

- App Store and Apple Music lists: one filled action per screen, row buttons tinted but not filled.
- Apple Music Downloads: progress as a ring on the artwork, not a bar under the row.
- Helmarr: a row's status in words under its title, actions under ⋯.

## Decisions taken

- Row buttons are outlined on web and glass on iOS, the same as area A (#115).
- Web Downloads puts Ready to check first, in its own section linking to Review, as on the iPhone.
- History drops the year for dates in this year, as the iPhone does.
- Old wishlist rows are fixed by naming them on read and with a one-time Deezer pass, not a
  stored migration of the query: the query stays what Soulseek is searched with.
- README index for round 5 is left to the round's last PR, to avoid three PRs editing one table.

## Screenshots

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-5-hierarchy-b/downloads-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-5-hierarchy-b/downloads-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-5-hierarchy-b/playlist-missing-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-5-hierarchy-b/playlist-missing-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-5-hierarchy-b/history-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-5-hierarchy-b/history-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-5-hierarchy-b/wishlist-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-5-hierarchy-b/wishlist-phone-after.jpg?raw=true) |

More: [all images](https://github.com/PndaMan/delune/tree/pr-assets/ui-round-5-hierarchy-b). iOS after shots: this PR's `ios-screenshots` artifact.
