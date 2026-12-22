# Round 8, spacing and rhythm: Search, Release, Album, Artist, Review, Inbox (2026-12-22)

Pillar 4 rules: every gap from the 4 pt scale ([spacing-scale.md](spacing-scale.md)), a 20 pt page
margin and 40 pt between sections on both platforms, tight inside a row and loose between rows, one row
height per list, and 44 pt tap targets. This round also built the shared scale, its check, and swapped the
whole app onto it. Graded from code first (loading, empty, error and filtered states), then web
Playwright shots (phone 390×844 and desktop 1440, mocked API, 150 ms) and the iOS simulator shots from CI.

Columns, 1–10: **Rhythm** consistent margins, section spacing, one leading edge, and density against
Apple Music, Nautiline and Helmarr; **Targets** tap areas on touch; **Overall** the full rubric
(Verbosity, Hierarchy, Visual polish, Controls, States, Consistency, Speed). Rhythm mean over these 12
screens **6.3 → 8.0**; overall **7.96 → 8.21**.

| Screen | Rhythm | Targets | Overall | What changed |
|---|---|---|---|---|
| Web search results | 5→8 | 4→9 | 8→8.5 | the phone margin was 16, now 20 like every page (desktop 40). Every block sat 24 below the last, so nothing grouped; now the title block, then 24 to the artist and kinds, then 40 between sections. The quality filters sat above the Deezer albums they don't touch; they now sit with Songs and Copies, the lists they narrow (proximity, Apple Music's filter row over its list). Shelf tiles 16 apart, as on Home. Kinds, chips and the filter field were 36–40 px tall, now 44 on touch |
| Web release modal | 6→8 | 3→9 | 8→8.5 | the phone margin was 24 on the cover and 24 on the tracks; both are 20. Track rows were 38 px, now 44 on a phone (one tap per row, Apple Music) and 40 in the desktop columns. Cover to title and title block to Download are both 24; artist to facts 8 |
| Web Album | 7→8 | 7→9 | 8→8 | cover to title 24 (was 20), title block to the actions 24 (was 16); track number to title 12 (was 16, Apple Music's 12) |
| Web Artist | 6→8 | 7→9 | 7.5→8 | the hero started 40 below the bar on a phone, now 24; section headers 12 above their tiles (was 16, matching Search); title to Follow 24 |
| Web Review | 6→8 | 2→9 | 8→8 | Recently imported sat 56 below the list, now the 40 section gap; the sticky Import bar on a phone stopped 4 px short of each edge, now it bleeds to the screen and its content keeps the 20 margin; play buttons and timestamps (28 px) answer a 44 px tap |
| Web notifications | 7→8 | 5→9 | 7→7.5 | the header was 16 in and the rows 20; both 20 now. Clear and Get (28 px) answer a 44 px tap |
| iOS Release sheet | 7→8 | 8→8 | 8.5→8.5 | title block to Download 24 (was 20), 64 after the last track; the request note field gets the 3:1 field edge |
| iOS Album | 7→8 | 8→8 | 8.5→8.5 | title block to the action 24 (was 20); 64 after the last track (was 24) |
| iOS Artist | 3→8 | 8→8 | 7.5→8.5 | a square artist photo pushed the page wider than the screen, so the name, the button and the grid sat about 5 pt from the edges. The photo is an overlay now and the page keeps its 20 margin (Nautiline's full-bleed photo, text on the margin). Download missing sits 24 under the facts; section headers 12 above their grid |
| iOS Review detail | 7→8 | 8→8 | 8→8 | cover to title 24 (was 20), as on Album and Release |
| iOS Search | 7→8 | 6→8 | 8.5→8.5 | swapped onto the tokens (off-grid 6, 9, 13 and 14 gaps are gone); Wish for it on Search home is a regular-size glass button, not a small one |
| iOS Inbox | 8→8 | 8→8 | 8→8 | already on the scale; swapped onto tokens only |

Patterns and where they come from: a 20 pt margin with full-bleed artwork and text on the margin
(Nautiline, Apple Music); 40 between sections and 12 from a header to its shelf, tiles 16 apart (Spotify
shelves, Apple Music); filters directly above the list they filter (Apple Music, Helmarr's job list);
44 pt track rows on a phone (Apple Music); cover, title block and the one action 24 apart (Apple Music's
album page).

## Decisions taken

- The scale is Tailwind's own whole steps (1 = 4 px), with named roles in `@theme static`
  (`page`, `section`, `group`, `row`, `inline`, `hair`, `hit`) so web and iOS read the same words.
  Existing iOS names (`xxs`…`xxl`, `page`, `section`) stay as they were; roles are added beside them.
- 2 pt (`0.5`, `Spacing.hair`) is allowed, for title to detail only; 1.5, 2.5 and 3.5 are not.
- Ties in the swap round up (more space, bigger targets), except row padding (`py-3.5` → 12) and title to
  detail (`mt-1.5` → 4).
- Web tap areas come from one coarse-pointer rule in the base layer, not per-component sizes, so desktop
  density stays and every touch target reaches 44 px. Controls that contain other controls are skipped.
- iOS system buttons at the regular size keep Apple's hit region; only custom small controls use
  `.hitTarget()`.
- End-of-page room is two tokens, `end` (64) and `clearance` (120, when something floats over the
  bottom), instead of 64, 80, 96 and 120.
- Glass fields (the request note, the chat composer) get the 3:1 `fieldBorder` edge; flat fields in list
  rows keep none, as in Settings.

## Left for later (files open PRs touch)

Kept on their raw numbers so the PRs editing them merge cleanly: `AdminSettings.swift`, `hunts-section.tsx`
(#142); `WatchViews.swift`, `SplitAlbumsView.swift`, `LibraryCheck.swift`, `LibraryHealthSettings.swift`,
`SettingsKit.swift`, `UnplayedSettings.swift`, `best-copy.tsx`, `library-health-panel.tsx`,
`library-tags-panel.tsx`, `split-albums-panel.tsx`, `storage-panel.tsx`, `unplayed-panel.tsx`,
`watch-rows.tsx` (#150, #152, opened during this round); `app-shell.tsx` (the web rail, another
session's). `SavedPlaylistView.swift` (#144) merged during the round and is swapped here. Counts are in
`web/test/spacing-scale.test.ts`; once those PRs merge, run the same swap on them and lower the lines.

## Worst left

1. The web phone search keeps the kinds row and the quality chips as two pill rows; round 10 should fold
   one into the other.
2. The release modal's desktop columns are 40 px rows; on a touch laptop they rely on the tap-area rule.
3. The iOS chat send button (30 pt glass) relies on the glass padding for its 44 pt.

## Shots

Web, night, phone 390 and desktop 1440. iOS shots from CI are linked in the PR.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/search-copies-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/search-copies-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/search-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/search-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/release-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/release-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/album-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/album-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/artist-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/artist-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/review-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/review-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/inbox-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/inbox-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/release-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-a/release-desktop-after.jpg?raw=true) |
