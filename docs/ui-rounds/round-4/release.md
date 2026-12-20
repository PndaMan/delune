# Round 4: Release, Album and Artist (2026-12-20)

Scope: the iOS Release sheet (and its repeat prompt), Album, Artist (and its failed state), iOS
owned search results, the web release modal and the web search result rows. These were blocked
in round 3 by #74 and #76. Aim: Nautiline and Apple Music, so a big cover, the title, one facts
row, a single Download, and the rest under ⋯. Mean over these 8 screens **6.57 → 7.32**. Graded
from code first, then web Playwright shots (phone 390×844, desktop 1440, mocked API, 150 ms)
and the CI `ios-screenshots`.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| iOS Release sheet | 6→8 | 7→8 | 5→7 | 7→8 | 7 | 6→8 | 7 | 6→8 | cover full width; quality line folded into one facts row; who and how fast, Every track and the folder's other files under ⋯; "Download" |
| iOS Release, repeat | 7→8 | 7→8 | 6→7 | 7→8 | 7 | 7→8 | 7 | 7→8 | same sheet; the facts no longer wrap mid-word |
| iOS Album | 7→8 | 8 | 7→8 | 7→8 | 7 | 7→8 | 6 | 7→8 | cover full width; artist in the accent; "1997, 53 min" with the library's copy in green on the same row |
| iOS Artist | 7→8 | 7→8 | 7 | 6→8 | 7 | 7→8 | 6 | 7 | one full-width "Download 6 missing albums"; Follow and Search Soulseek under ⋯; no "In library" under every cover |
| iOS Artist, failed | 7→8 | 6→7 | 6 | 6→8 | 6→7 | 7→8 | 7 | 6→7 | no Follow button or blank facts line over the error |
| iOS Search results, owned | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | not changed: the iOS Search agent owns `SearchResults.swift` |
| Web release modal | 5→8 | 6→8 | 6→7 | 5→8 | 7 | 6→8 | 6 | 6→7 | big cover; one facts row; Download plus ⋯ (best copy, follow, keep complete, the sharer, hide, other files); no per-track quality or size |
| Web search result rows | 6→7 | 6→7 | 6 | 7 | 7 | 6→7 | 6 | 6→7 | no "24 bit, 96 kHz" or "shared by" lines; plain coloured status words, not pills; "4 ahead"; no keyboard hint line |

## Changelog

- iOS Release sheet: the cover spans the page; title, artist in the accent, then one row:
  "FLAC 24/96, 53 min, 1.28 GB, Ready" (+N when it fills in missing tracks, a warning when the
  sharer mostly failed before). The sharer and their speed, Every track, wishlist, follow, hide
  and the folder's other files are under ⋯. The button says "Download", or "Download 3 of 12".
  Read `ReleaseView.swift`.
- iOS Album: the cover spans the page; "1997, 53 min" and, when owned, the library's quality with
  a tick on the same row. Read `AlbumView.swift`.
- iOS Artist: one full-width "Download 6 missing albums"; Follow and Search Soulseek under ⋯;
  the cover tick says it's in the library, so no "In library" under each; nothing but the error
  when the lookup fails. Read `ArtistView.swift`.
- Web release modal: a big cover (300 px on phones, up to 420 px on desktop), title, artist, one
  facts row; Download with a ⋯ beside it on both layouts. Under ⋯: Every track or Whole folder
  when they apply, Get best copy, Follow artist, Keep album complete, the sharer with their speed
  (opens their page), Hide, and the folder's other files. Tracks show a quality only when the
  folder's files differ. Read `release-modal.tsx`, `follow-button.tsx`.
- Web search rows: the quality column is just the label (detail on hover); the release column
  is title and artist; badges are coloured words; "4 ahead" as on iOS; no "Speed unknown"; no
  "Use ↑ ↓ to move through results" line. Read `results/result-row.tsx`, `search-page.tsx`.

## Decisions taken

- Follow on the iPhone artist page moves under ⋯, so Download missing is the one button
  (Apple Music keeps its favourite in the toolbar too).
- Who shares a copy, and how fast, moves under ⋯ on both apps; the facts row keeps quality,
  length, size and Ready, which decide the download.
- "12 tracks" leaves the facts rows: the tracklist below counts them.
- Mixed-quality folders read "FLAC 16/44.1 or better" instead of a separate "lowest" tag.
- Get best copy from a release goes under ⋯: the copy on screen is what Download gets.

## Before and after

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/ios-release-sheet-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/ios-release-sheet-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/ios-release-repeat-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/ios-release-repeat-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/ios-album-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/ios-album-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/ios-artist-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/ios-artist-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/ios-artist-failed-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/ios-artist-failed-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/web-release-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/web-release-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/web-release-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/web-release-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/web-search-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/web-search-desktop-after.jpg?raw=true) |

The web ⋯ menu: ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-4-release/web-release-menu-phone-after.jpg?raw=true)

## Worst left

iOS Search results, owned (another agent's files), iOS Artist speed (no cache, loads every
visit), web search rows polish (the desktop table still reads as a spreadsheet).
