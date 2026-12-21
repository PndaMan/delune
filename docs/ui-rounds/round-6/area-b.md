# Round 6, typography: Downloads, Wishlist, History, Requests, Playlists, Add music, Sign in, Pairing (2026-12-20)

Pillar 2 rules, on the scale round 6 A built ([type-scale.md](type-scale.md)): at most three sizes under the
title, body 15 or more, nothing under 12 px or 11 pt, every iOS font scaling with Dynamic Type, tabular
figures, one-line row titles and no third line under them. Graded from code first (loading, empty, error,
partial), then web Playwright shots (phone 390×844, desktop 1440, mocked API, 150 ms) and the CI
`ios-screenshots` artifact. "Sizes" counts text sizes under the title, buttons aside. Overall mean over the
16 unblocked screens **7.06 → 7.81**.

| Screen | Sizes | Type | Hier. | Consist. | Overall | What changed |
|---|---|---|---|---|---|---|
| Web Wishlist | 5 → 3 | 5→8 | 7→8 | 7→8 | 7→8 | title 28 like every sheet; groups are 22 headings; rows two lines, "Burial, downloading", the state in its colour; search hits 16 over 14, not 15 over 13 |
| Web History | 3 | 7→8 | 7→8 | 7→8 | 7→8 | rows two lines: the album, then "Big Thief, failed" with the outcome in its colour; titles medium, not semibold |
| Web Playlists | 2 | 7→8 | 7 | 7→8 | 7 | "16 songs, 10 missing" on one line, the count in the brand colour; no third line |
| Web Playlist | 3 | 8 | 8 | 8 | 7 | not changed: 15 facts and tracks, 14 artist, 13 time already |
| Web Missing | 4 → 3 | 6→8 | 7→8 | 7→8 | 7→8 | Available, On the way, Unavailable are 22 headings (were 18); the state sits after the artist ("Big Thief, 46%"), no 13 px third line |
| Web Sign in | 3 | 8 | 8 | 8 | 8 | not changed: fields 16, labels and errors 14, the one safety line 13 |
| Web Pair a phone | 2 → 3 | 6→8 | 6→8 | 7→8 | 7→8 | the code was the title's size (28) and louder than "Pair a phone" (22); now title 28, code 22 under the QR, address field 16 |
| Web Add music | 2 → 2 | 6→8 | 7→8 | 7→8 | 7→8 | title 28; album and artist fields 16 (14 zoomed iOS Safari), labels 14 not 13; the file count 16 with tabular figures |
| iOS History | 4 → 3 | 6→8 | 7→8 | 7→8 | 7→8 | rows two lines like the web; the date 13, not 12 |
| iOS Requests | 4 → 3 | 6→8 | 7→8 | 7→8 | 7→8 | up to five lines per row became three: artist, then the state in its colour with the note or the decline reason after it, all 14 |
| iOS Playlists | 3 → 2 | 7→8 | 7→8 | 7→8 | 7→8 | "16 songs, 10 missing" on one line, as on the web |
| iOS Playlist | 4 → 3 | 6→8 | 8 | 7→8 | 7→8 | songs 15 medium like every tracklist (were 16); the facts line 15 in the secondary colour, as on Release |
| iOS Missing | 4 → 3 | 6→8 | 7→8 | 7→8 | 7→8 | the state follows the artist on one 14 line, with its glyph; "Not found" songs too |
| iOS Sign in | 4 → 3 | 6→8 | 8 | 7→8 | 7→8 | Stay signed in 16 like the fields; Sign in 15 semibold like the web (was 18); wordmark on the display role's tracking |
| iOS Pairing | 3 | 7→8 | 8 | 7→8 | 7→8 | title on the role's tracking; the hint pointed at Settings, but the code is under Pair a phone in the profile menu |
| iOS Add music row | 3 | 7 | 7 | 8 | 7 | not changed: it sits in the Downloads list and matches the download rows (#114 owns them) |
| Web Downloads, Requests, Playlist import | | | | | blocked by #114 (merged as this PR finished; next round) | `downloads-page`, `requests-section`, `hunts-section`, `playlist-import` |
| iOS Downloads, Wishlist, Playlist import | | | | | blocked by #114 (merged as this PR finished; next round) | `DownloadsView`, `HuntViews`, `WishlistView`, `PlaylistImportView` |

No area B file is in the type-scale baseline except the #114 files above: every unblocked file was already on
the scale, and what this round fixed is how many roles each screen mixes. #114 merged with a stale baseline and
left main's check red; this PR lowers `hunts-section` (10→8), `requests-section` (7→6) and `watch-rows`
(20→18), and allows `PlaylistImportView` 8, not 7, because #114 added a raw size there and #123 now owns the file.

## Decisions taken

- Rows in area B have one detail line under the title: the artist, then the state in its colour after a comma
  ("Burial, downloading"). Apple Music and Last.fm keep it to two lines. Requests on iOS keep a second detail
  line, because a decline reason is for the requester to read.
- Every sheet title is 28 (Wishlist, Add music, Pair a phone), as round 6 A set for Release and Album.
- Group headings inside lists are 22 (`section`), as Search and Artist use, not 18.
- Row titles are medium weight, not semibold: "every heading Semibold" is research.md's anti-pattern.
- Form fields are 16 on web and iOS. Under 16 px, iOS Safari zooms into the field.
- The pairing code is 22 under the QR, a step under the title: the phone reads the QR, and the code can't be
  typed on iOS.
- `PlaylistImportView` baseline goes up by one (shortcut, flagged): #114 added the raw size and #123 owns the file, so
  fixing it there would conflict. The fix is one `.plex(role)` swap once #123 merges.
- The iOS pairing hint now names Pair a phone, where the code really is. That's a fact, not a caption.

## Left for later

#114's files (above). After it merges, run round 6 A's codemods on them and apply the two-line rows here.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b/wishlist-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b/wishlist-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b/history-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b/history-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b/playlist-missing-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b/playlist-missing-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b/pair-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b/pair-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b/playlists-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b/playlists-phone-after.jpg?raw=true) |

## Worst left

Downloads, the busiest screen in the area, still mixes three-line rows and raw sizes (#114).

## Leftovers (after #114, 2026-12-21)

The screens #114 held. Same rules and method: code first (loading, empty, error, partial), then web Playwright shots
(phone 390×844, desktop 1440, mocked API, 150 ms) and the CI `ios-screenshots` artifact. Overall mean over the 7
screens **6.71 → 7.86**.

| Screen | Sizes | Type | Hier. | Consist. | Overall | What changed |
|---|---|---|---|---|---|---|
| Web Downloads | 6 → 3 | 5→8 | 7→8 | 6→8 | 6→8 | rows two lines: the album, then "Radiohead, track 7 of 10 from vinylghost" with the state in its colour; covers 56/64 like every list; on phones the figure leads the detail line ("72%, track 7…"), on desktop it has its own column over the size; Ready to check rows drop "Ready for review" (the section and the Review button say it); files 14 throughout; the loading skeleton is rows, not 112 px boxes |
| Web Requests | 4 → 3 | 6→8 | 7→8 | 7→8 | 7→8 | "Four Tet, for Sam, downloading" on one line; the note or the decline reason is the one extra line, same 14; the decline field 16 |
| Web Best copies | 5 → 3 | 5→8 | 6→7 | 6→8 | 6→7 | "Caroline Polachek, pick a copy" on one line; the server's note 14 not 13; copies to pick, tried copies and their problems all 14 |
| iOS Downloads | 5 → 3 | 5→8 | 7→8 | 7→8 | 7→8 | download, best-copy and Add music rows two lines with 56 covers (were 64 and three lines); % and speed 14 in one column; Ready to check rows 16 over 14, the big cover stays; the hunt's note moved to its sheet |
| iOS Download sheet | 4 → 3 | 6→8 | 7→8 | 7→8 | 7→8 | title 28 like Release (was 18); artist and state 15, the size of the files; bytes 13 |
| iOS Best copy sheet | 4 → 3 | 6→8 | 7→8 | 7→8 | 7→8 | title 28; copies and tried copies 15 over 13 problems, as a tracklist |
| iOS Wishlist | 3 → 2 | 7→8 | 7→8 | 7→8 | 7→8 | title 28 like the web's sheet (was 34); rows two lines, "Burial, downloading"; titles one line (were two) |

All six files are off the type-scale baseline: every raw size became a role or `.glyph`.

### Decisions taken

- Download states follow the artist after a comma, lower-cased, except errors and lines that start with a Soulseek
  name: names are case-sensitive.
- A failed download's reason may take two lines, like a decline reason on Requests: it says what to do next.
- Ready to check rows on web don't repeat "Ready for review"; they still say "checking the files" while a check runs.
- Web phones: the progress figure moves into the detail line, so the row keeps one control column (pause, ⋯).
- iOS hunt rows drop the server's note (it's on the hunt's sheet) and show a spinner on the right while busy; the web,
  with no sheet, keeps the note as the row's one extra line.
- iOS Ready to check rows keep their 92 pt cover and verdict line, but the title is 16 not 18, so Downloads has one
  row size. `StatusLine` got a `role:` (default footnote) so these rows and sheets can set theirs.
- Sheet detail lines are 15 (the tracklist's size), not 14, so a sheet uses 22, 15 and 13 only.
- The iOS Wishlist sets its 28 title locally rather than adding a role to the shared `PageTitle`: a shared file
  would reshoot every iOS screen.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b2/downloads-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b2/downloads-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b2/downloads-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b2/downloads-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b2/ios-downloads-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b2/ios-downloads-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b2/ios-wishlist-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b2/ios-wishlist-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b2/ios-download-sheet-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-b2/ios-download-sheet-after.png?raw=true) |

### Worst left

Web Best copies (7): a copy to pick wraps to three lines on phones beside "Get this one". Playlist import is still
blocked by #123.
