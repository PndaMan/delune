# Round 4: Review (2026-12-20)

Scope: iOS Review list (the Ready to check rows), Review detail, review-empty, review-deleted, and
web Review. Graded from code first (loading, checking, error, blocked, faulty, clean, someone
else's, waiting for approval, empty), then the CI `ios-screenshots` and web Playwright shots
(phone 390×844, desktop 1440, mocked API, 150 ms).

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| iOS Review detail | 5→8 | 6→8 | 6→8 | 7→8 | 7→8 | 6→8 | 7 | 6→8 | one quality line under the artist ("FLAC 16/44.1 11 tracks, 43 min"); no file name, kHz or quality under each track; tap a track to play; Approve or Import alone, Delete and Find another copy under ⋯ |
| iOS Review list | 6→8 | 7→8 | 7→8 | 7 | 7 | 7→8 | 7 | 7→8 | three lines, not four: "Mitski, for Maya"; a tick and the quality when clean instead of "11 tracks from x play cleanly" |
| iOS review-deleted | 6→7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | same rows as the list |
| iOS review-empty | 7 | 6 | 7 | 7 | 7 | 7 | 7 | 7 | blocked: it's the Downloads page (`DownloadsView.swift`, open PR #88) |
| Web Review | 6→8 | 7→8 | 6→8 | 7→8 | 7→8 | 7→8 | 6 | 7→8 | no card; one quality line per release; no quality under each track; Import or Approve alone, Delete and Find another copy under ⋯; "Checking every file" |

## Changelog

- iOS Review detail: the release gets one line under the artist: a tick when it plays cleanly,
  the quality most tracks share, then the count and length. Trouble goes on a second line.
  Tracks are the number, the title and the time. A track shows its quality only when it differs
  from the release's, and the cutoff only when it gives away a lossy source ("stops at 16 kHz").
  The play circles are gone: tap a track to play it and the number becomes a moving waveform.
  The spectrogram is on a swipe or a long press. "11 tracks" header gone. One button at the
  bottom: "Approve" for someone else's album, "Import" for yours, "Import anyway" when faulty,
  "Waiting for approval" when it isn't yours to import. Delete and Find another copy sit under
  ⋯ in the top bar. "Requested by Maya" joins the artist line ("Phoebe Bridgers, 2020, for Maya").
  A failed check uses the shared error state. Read `ReviewView.swift`, `ReviewPlayer.swift`.
- iOS Review list: "For Maya" moves onto the artist line; a clean check reads as a tick and
  "FLAC 16/44.1"; "Checking" while it runs.
- Web Review: flat rows separated by a hairline, no boxed card. The same quality line as iOS. A
  track shows its quality only when it differs. The ⋯ menu holds Find another copy and Delete,
  so the primary stands alone (the sticky bar on phones too). "Recently imported" is flat rows.
  The check error is just the error. Read `review-page.tsx`.

## Decisions taken

- The button says "Approve" only for someone else's album; your own says "Import". Both import.
- The spectrogram moves from a tap on the time to a swipe or a long press, so a tap on the row
  plays it.
- A release's quality is the label most tracks share; tracks that differ show their own.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-review/ios-review-detail-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-review/ios-review-detail-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-review/ios-review-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-review/ios-review-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-review/web-review-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-review/web-review-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-review/web-review-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-review/web-review-desktop-after.jpg?raw=true) |

## Worst left

iOS review-empty (the Downloads page, open PR #88). Web Review covers are placeholders until
artwork loads, and Speed stays at 6 (no change to loading here).
