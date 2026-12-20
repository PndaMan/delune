# Round 5, hierarchy and layout: Explore, Stats, Radar, People, Person, Invite (2026-12-20)

Pillar 1 rules: one focal point per screen, at most one filled (or `.glassProminent`) action,
glass only on floating controls, flat rows instead of boxed lists, one leading edge, and Apple
Music's order on album screens (cover, title, one facts line, the action, then the tracks). Graded
from code first (loading, empty, failed, partial, read-only), then web Playwright shots (phone
390×844, desktop 1440, mocked API, 150 ms) and the CI `ios-screenshots`. Mean over the 10 screens
changed or graded **6.9 → 7.7**.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Web Explore (home shelves) | 7 | 5→8 | 6→7 | 6→8 | 7 | 6→7 | 7 | 6→7 | shelf tiles are cover, title and artist only, like Doppler; the outlined Get best copy or Play under every tile is gone (it waits in the album sheet), so a shelf is no longer a wall of equal buttons of uneven height; owned albums show the in-library mark on the cover |
| Web shelf page | 7 | 6→8 | 6→7 | 6→8 | 7 | 7 | 7 | 6→7 | the same cover-only tiles in the grid |
| Web Stats | 7→8 | 6→8 | 6→7 | 7 | 7 | 6→8 | 7 | 7→8 | the four totals are one facts line under the big number, not four rows that compete with it; Sound quality leads at full width; top lists are ranked flat rows (as on the iPhone), not a progress bar under every row |
| iOS Stats | 8 | 7→8 | 7 | 8 | 7 | 8 | 7 | 7→8 | totals are one facts line under the number, as on web |
| iOS Radar | 8 | 6→8 | 7 | 7 | 7 | 7 | 7 | 7→8 | out-now groups lead as the grid; Coming soon is a smaller shelf after the newest group instead of the first thing on the page |
| iOS Explore pick | 8 | 7→8 | 8 | 8 | 7 | 7→8 | 7 | 7→8 | Apple Music order: artist in the accent, year, songs and length as one facts line under it (the songs-and-length row above the tracks is gone) |
| iOS Person | 8 | 6→8 | 7 | 8 | 7 | 7→8 | 7 | 7→8 | photo on the leading edge with the username and last sign-in beside it, instead of a centred hero repeating the page title |
| iOS Invite | 8 | 7→8 | 7 | 7→8 | 7 | 7 | 7 | 7→8 | Cancel on the leading edge, Done on the trailing edge once they're in (Contacts' new-contact sheet); Invite, then Share, is the one filled action |
| iOS People | 8 | 8 | 7 | 8 | 7 | 8 | 7 | 8 | not changed: flat rows with leading photos already |
| Web Invite | 8 | 8 | 7 | 8 | 7 | 7 | 7 | 7 | not changed: one form, one filled button |

## Blocked (files in open PRs)

- iOS Explore root, Concerts, Upgrades: `ExploreView.swift`, `ShelfViews.swift`, `WatchViews.swift` (#114).
- Web Concerts, Upgrades: `watch-rows.tsx` (#114). Web Radar: `radar-page.tsx` (#114).
- Diary, web and iOS: `diary-page.tsx`, `DiaryView.swift`, `SettingsKit.swift` (#93).
- Profile body: `SettingsView.swift` (#99, #101, #108, #93). Web People and Person: `settings-page.tsx` (#101, #108).

## Decisions taken

- Explore shelves drop the per-tile button; Get best copy and Play are one tap away in the album
  sheet. Doppler and Apple Music shelves carry no buttons.
- Stats top lists become ranked rows on web to match the iPhone; the bar chart stays only where
  order means something (decades, months) and for the quality split.
- Radar keeps `RadarView.grouped` unchanged (and its test); only the display order moves.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-c/home-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-c/home-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-c/shelf-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-c/shelf-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-c/stats-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-c/stats-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-c/stats-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-c/stats-desktop-after.jpg?raw=true) |

## Worst left

Everything blocked above, chiefly the iOS Explore root and Profile body. RadarCard's "Soon" badge
is glass on content (`SearchHome.swift`, #114).
