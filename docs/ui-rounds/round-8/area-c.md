# Round 8, spacing and rhythm: Soulseek, Settings, People, Library, Explore, Stats, Diary, Messages (2026-12-22)

Same rules as [area A](area-a.md) on the [4 pt scale](spacing-scale.md): one leading edge on the 20 page
margin, 40 between sections, 24 between groups, 12 inside a row, 2 from a title to its detail, 44 tap
targets. Graded from code first (loading, empty, error, locked and read-only states), then web Playwright
shots (phone 390×844 and desktop 1440, mocked API, 150 ms) and the iOS simulator shots from CI.
Connections, Notifications and Library crash in the mocked harness before and after (fixture gaps), so those were graded from code. Touch targets measured with the round's `hit.mjs` (phone, coarse pointer).

Columns, 1–10: **Rhythm** margins, section spacing, one leading edge, density against Apple Settings,
Apple Music, Nautiline and Helmarr; **Targets** tap areas on touch; **Overall** the full rubric. Rhythm mean
over these 16 screens **6.2 → 8.0**; overall **7.6 → 8.0**.

| Screen | Rhythm | Targets | Overall | What changed |
|---|---|---|---|---|
| Web Settings list (phone) | 7→8 | 9→9 | 8→8 | groups were 24 apart with the header 4 above its rows; now 40 between groups (Apple Settings' grouped gap) and rows a fixed 44 min height |
| Web Your account | 5→8 | 8→9 | 7→8 | the account block was a bordered card whose avatar sat 40 in from the edge, then rows at 24; now flat on the 20 margin with the rows 24 below; Sources 40 below the preferences (was 24); the ListenBrainz token field is 44 on touch (was 36) |
| Web People / person | 6→8 | 9→9 | 7.5→8 | every row sat 4 px in from the title (`px-1`), so the list had a second leading edge; now one edge. New members, Limits and permissions sit 40 below the list (was 32); name to role 2 |
| Web Library and imports | 6→8 | 9→9 | 7.5→8 | parts were 48 apart, now 40; lyrics and naming rows on the edge (were 4 in) |
| Web Automation | 5→8 | 9→9 | 7→8 | a bordered card with rows 20 in from its edge; now flat divided rows on the margin, 44 high |
| Web Connections | 5→8 | 9→9 | 7→8 | three stacked cards 12 apart with content 16–20 in; now one flat divided list on the margin, the open form 24 above the next row; "Being found" is a flat row, 40 below |
| Web Other sources | 5→8 | 9→9 | 7→8 | the order list was a bordered card with rows 20 in; flat now |
| Web Notifications, Services, Health | 5→8 | 9→9 | 7.5→8 | these panels kept the 20 px inner padding of cards they lost a round ago, so their text started 40 from the screen edge; it starts on the margin now, sections 24 apart |
| Web Bandcamp | 5→8 | 9→9 | 7→7.5 | linked and unlinked states were bordered cards; flat now, title to detail 2, controls 24 below |
| Web Soulseek People | 4→8 | 9→9 | 7.5→8 | the Soulseek pages had a 16 px phone margin and a title 8 higher than every other page; now 20 and the shared title position. Sharing and Upload slots were 48 and 52 high; both 48. Blocked and Favourites sit 40 apart; blocked monograms 40 like the rest |
| Web Soulseek user | 5→8 | 9→9 | 7.5→8 | the profile started 72 below the sharing rows (40 + its own 40); now 40. Location 2 under the name, bio 12, Message 24. The sticky folder filter bled to 16 px, now to the 20 margin |
| Web Messages and Rooms | 5→8 | 7→9 | 7.5→8 | the compose and room fields sat 12 in from the screen while the rows sat 20; both on 20 now, and 44 high on touch (were 40). Chat bubbles and the composer use the same margin |
| Web Uploads | 6→8 | 9→9 | 7.5→8 | sections 40 apart (were 40 by accident of `space-y-10`, now the token); people and album rows were 8 in from the edge; on it now |
| Web Explore (home feed, shelves, radar) | 6→8 | 9→9 | 7.5→8 | Recent was 150 wide, Out now 152, Recently added and New releases 132: four tile sizes on one page. All 152 now (Apple Music's one shelf size); shelves bleed with `-mx-page px-page`; the radar page's sections 40, header 12 |
| Web Stats, Diary | 7→8 | 9→9 | 8→8 | Stats card titles 12 above their rows; Diary months 40 apart (were 32), the album page's cover, title and stars 24 apart and the tracks 40 below |
| iOS Soulseek People, Stats | 6→8 | 8→8 | 8→8 | iOS was already on the tokens; the status rows sat 20 below Recently browsed, now 40; the lookup field sits 12 under who you are (was 24, so it read as its own section); browsed people are 44 like favourites (were 40). Stats: the big number sat 20 under its title, now 8, like the web |

## Decisions taken

- Settings sections on the phone list are page sections, 40 apart, with no gap between the small header
  and its first row (the row's own 12 padding is the header-to-content 12).
- Every remaining bordered settings card in area C (account, Automation, Connections, Other sources,
  Being found, Bandcamp) became flat divided rows on the page margin, the user's "no grouped-card
  settings lists" rule. Warnings (the destructive strip) keep their wash.
- Fields that were 36–40 px tall get `pointer-coarse:h-11` at the call site instead of changing the shared
  `Input`, so area B and desktop density are untouched.
- One shelf tile width, 152, across Explore on phone and desktop.
- The Soulseek layout uses the same title position as `PageFrame` (pt-10, sm:pt-14).
- `SectionHeader` (shared, iOS) and `SettingsView` (Profile root) were left alone.

## Left for later (files open PRs touch)

#150 merged during the round: its area C files are swapped onto the scale and off the baseline
(`WatchViews.swift`, `SplitAlbumsView.swift`, `UnplayedSettings.swift`, `CheckLoad.swift`, and on web
`library-tags-panel`, `split-albums-panel`, `storage-panel`, `unplayed-panel`, `watch-rows`), and their rows
moved onto the leading edge (they sat 4 px in). Still on raw numbers for #152 and #142: `LibraryCheck.swift`,
`LibraryHealthSettings.swift`, `SettingsKit.swift`, `SettingsView.swift` (Profile body), `best-copy`,
`library-health-panel`, `AdminSettings.swift`, `hunts-section`. When they merge, run
`~/.local/share/delune-agents/round-8-a/tools/*_swap.py` on them and lower the lines.

## Worst left

1. iOS Profile body: Most played sits about 20 above the rows under it; needs the 40 section gap
   (SettingsView, in #150/#152).
2. iOS `SectionHeader` adds 24 on top of the list's own header padding, so section gaps in plain Lists run
   to about 60; one shared fix for every area.
3. Settings health panels (#152) still sit 4 px in.

## Shots

Web, night. iOS shots from CI are linked in the PR.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/account-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/account-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/people-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/people-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/soulseek-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/soulseek-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/user-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/user-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/messages-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/messages-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/sources-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/sources-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/settings-root-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/settings-root-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/explore-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-8-spacing-c/explore-phone-after.jpg?raw=true) |
