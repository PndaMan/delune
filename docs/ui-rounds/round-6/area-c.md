# Round 6, typography: Soulseek, Settings, People, Library, Explore, Profile, Stats, Diary (2026-12-20)

Pillar 2 rules, on the scale round 6 A built ([type-scale.md](type-scale.md)): at most three sizes under
the page title, body 15 or more, nothing under 12 px or 11 pt, Dynamic Type, tabular figures, one-line
row titles. Graded from code first, then web Playwright shots (phone 390×844, desktop 1440, narrow
360×780, mocked API, 150 ms). "Sizes" counts text sizes under the page title, buttons and count badges
aside. "Type" grades the pillar; "Overall" is the rubric mean, rounded. Mean overall over these 27
screens **7.04 → 7.19**; mean type grade **5.74 → 7.63**.

The pattern for every settings page, web and iPhone, is Apple Settings': a heading, rows, and one quiet
size for everything secondary. On the web that is headline 18 for a group's headings, body 15 for rows
and their values, footnote 13 for hints, errors and times. Soulseek pages follow Apple Messages: the name
and the preview at the row size, the time one step down.

| Screen | Sizes | Type | Overall | What changed |
|---|---|---|---|---|
| Web Settings list and sidebar | 5 → 2 | 5→8 | 7 | headers 13 semibold on both the phone list and the sidebar (were 14 and 13), sidebar rows 15 (were 14.5), the group heading 22 (was 21) |
| Web Your account (Profile) | 6 → 3 | 5→8 | 7 | name 18, rows 15, role and devices 13; `/profile` lands here |
| Web People | 4 → 3 | 6→8 | 7 | "New members" 18 like every settings heading (was 16) |
| Web Person | 5 → 4 | 5→8 | 7→8 | photo on the leading edge with the name (22) and "maya, signed in 2 h ago" beside it, as on iPhone and an Apple Account page; no centred 96 px hero |
| Web Server, Connections, Other sources | 4 → 3 | 6→8 | 7 | headings 18 (were 16), hints 13 (were 14), the source numbers at row size |
| Web Library and imports | 6 → 5 | 5→6 | 6 | Library check, Tags and covers on the scale; Storage keeps its raw sizes (#106 owns `storage-panel.tsx`) |
| Web Notifications | 4 → 3 | 6→8 | 7 | rows and fields 15, notes and errors 13 |
| Web Sharing, Downloads (Soulseek settings) | 4 → 3 | 6→7 | 7 | labels 15, errors 13 |
| Web Soulseek People | 5 → 3 | 6→8 | 7 | people rows 15 medium (were 16), status line 15; headings 22, counts 13 |
| Web Messages, Rooms | 5 → 3 | 6→8 | 7 | previews at row size like Apple Messages (were 14), times 13 (were 12), the open thread's name 18 |
| Web Soulseek user | 5 → 3 | 6→8 | 7→8 | presence 18 regular under the name, like the artist under a title; facts and bio 15 in the secondary colour (were 14) |
| Web Uploads | 6 → 4 | 5→7 | 7 | the chart's dates 13 (were 12), rows 15, counts 13 |
| Web Stats | 6 → 3 | 6→8 | 8 | ranks at row size (were 18 bold), notes and chart labels 13 (were 14 and 12); the facts line wraps at 360 px instead of running off the edge |
| Web Explore home | 5 → 4 | 6→7 | 7 | the Soulseek warning row 14 like the tiles (was 16) |
| Web Diary | 5 → 3 | 6→8 | 7 | on the scale once #93 merged: rows 15 over 13 (artist was 13.5); the album's artist 18 regular and tracks 14 as on Release, "Logged" 13 |
| iOS Stats | 5 → 3 | 6→8 | 7→8 | rows 16 (were 18 medium), ranks 16 semibold (were 22 bold), values 13; the facts line at row size |
| iOS Soulseek People | 6 → 4 | 5→7 | 7 | our name 16 semibold (was 18), status rows and the slot count 16 like the rows above them (were 15 and 14) |
| iOS Messages, Rooms | 5 → 3 | 6→8 | 7 | an unread name is semibold, not a bigger size (16 jumped to 18); previews 15; times 13 (were 12) |
| iOS Soulseek user | 5 → 3 | 6→8 | 7→8 | status, facts and bio 16 (were 16, 14 and 15); the artist under a folder 13 |
| iOS Uploads | 6 → 4 | 5→7 | 7 | waiting and recent rows 16, every trailing figure 13, chart dates 13 (were 12) |
| iOS People, Person | 4 | 7 | 7 | limit rows stack at accessibility sizes; the rest needs `SettingsKit` (#106, #125) |
| iOS settings pages (Account, Appearance, Bandcamp, Library check, Split albums) | 5 → 4 | 6→7 | 7 | errors and notes 13 (were 14), accent names 13 (were 12), Library check's icon scales |
| iOS Explore pick | 5 → 3 | 6→8 | 8 | facts 15 and tracks 15 as on Album and Release, times 13 |
| iOS Diary album | 5 → 3 | 6→8 | 7 | tracks 15, "Logged" 13 |
| iOS Diary | 4 → 3 | 6→8 | 7 | month headings on the scale, the weekday under a day 13 (was 11.5) |
| iOS Explore root and shelves | 6 → 4 | 5→7 | 7 | on the scale once #114 merged (nine raw sizes, Plex 14.5 and 12.5 among them); icons scale; no layout change |
| Web Radar | 4 → 3 | 6→8 | 7 | section headings 22 like Stats (were 20), tiles 14 over 13 like every shelf |

Blocked, graded as is: iOS Concerts and Upgrades (`WatchViews.swift`, #123); iOS Profile root and the
settings rows themselves (`SettingsKit.swift`, `SettingsView.swift`: #93 merged, but #106 and #125 now hold them); web Concerts and Upgrades rows (`watch-rows.tsx`, #123); Storage and Unplayed (#106);
iOS Health and the web's own-downloader panel (`AdminSettings.swift`, `external-source.tsx`, #127).

## Dynamic Type at AX5 and the web at 360 px

- iOS, from code: every font in area C scales with Dynamic Type (`relativeTo:` through `TypeRole`), and
  every icon uses `.glyph(role)`. Before this round no screen changed its layout at accessibility sizes,
  so a name and its value shared one line at AX5 and the name was cut. A new `AdaptiveRow` puts the
  value under the name from AX1 up (Apple Settings does this): Stats lines and ranked lines, the
  Soulseek status rows, and People's limit rows (name above the stepper).
- iOS shots at AX5 need a launch argument in `ios.yml` (`-UIPreferredContentSizeCategoryName
  UICTContentSizeCategoryAccessibilityXXXL`), which #106 and #125 are editing. Left for when they merge.
- Web at 360 px: every area C page was shot at 360×780 and checked for anything running past the
  right edge. One did: Stats' facts line, whose commas sat inside unbreakable spans. Fixed.

## Decisions taken

- Settings, web and iPhone, use three sizes: a heading, the row size, and footnote for hints, errors and
  times. Apple Settings' footers are 13 pt; the 14 px "detail" size isn't used in settings any more.
- Messages: name and preview at row size, time a step down, as in Apple Messages. Unread is weight, not size.
- Web Person follows the iPhone and an Apple Account page: photo leading, name 22 beside it. The page title
  stays "People", so the phone back link is unchanged.
- Shelf and grid tiles keep 14 medium over 13: Search and Artist use the same tiles (area A).
- iOS settings values stay 14 and the section headers 15 because `SettingsKit.swift` sets them (#106, #125).
  Next: values at row size in the secondary colour, headers 13 semibold.
- Main's type-scale check went red when #114 merged (it shrank three baseline files and added one raw size
  to `PlaylistImportView.swift`, area B's). The baseline here matches main: those three go down, and
  `PlaylistImportView.swift` is allowed 8 until area B moves it onto the scale.
- `AdaptiveRow` is a new shared component (`ios/Delune/UI/Components/AdaptiveRow.swift`) so other areas can
  use it for the same AX5 problem.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/person-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/person-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/settings-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/settings-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/user-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/user-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/stats-narrow-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/stats-narrow-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/messages-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/messages-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/library-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-c/library-desktop-after.jpg?raw=true) |

## Worst left

Web Library and imports still has five sizes because Storage sits on raw sizes (#106). iOS settings rows
mix 16, 15 and 14 until `SettingsKit.swift` is free (#106, #125).
