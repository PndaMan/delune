# UI rounds

Each round grades every screen against a fixed rubric, fixes the worst, and grades again.
Each screen is graded from its code first (every state and branch), then the screenshots confirm.
A grade only goes up when a screenshot (or, for Speed, a timing) shows why.

**Rubric** (1–10 each; 7 = a polished indie app, 9 = Apple): Verbosity, Hierarchy, Visual polish,
Controls, States, Consistency, Speed. Overall is the rounded mean.

**Benchmarks**, from their App Store screenshots:
[Nautiline](https://apps.apple.com/app/id6755918140) puts artwork first: grids of covers, one title per
screen, no explanatory text anywhere. [Helmarr](https://apps.apple.com/app/id1638624921) is dense but
reads as label and value rows with status shown by coloured glyphs, never sentences.

**How**: iOS from CI demo screenshots (`ios-screenshots`). Web with Playwright, phone 390×844 and
desktop 1440, mocked API, 150 ms per request.

## Round 12, general check B: fresh eyes (2026-12-22)

- [Fresh eyes](round-12/fresh-eyes.md): a new person's eleven first-run tasks on web and iPhone. Play in Navidrome on
  an album you own, Ask for it for people who can't download, a one-step-at-a-time first run, errors that reconnect
  and point at the fix. Tasks 6.73 → 7.86; 32 screens on the path average 8.08.

## Round 11, general check A: consistency (2026-12-22)

- [iOS](round-11/ios.md): every iPhone screen for the same thing looking and behaving the same. One close at a
  sheet's top left and one 28 pt sheet title, one ⋯ (`MoreMenu`, `RowMoreMenu`), one row button, one empty line,
  one symbol per action, File naming saving as it changes like the web; a pattern library and a `bun test` check.
  Consistency 7.38 → 8.24, overall 7.99 → 8.22.

## Round 10, navigation and information architecture (2026-12-22)

- [Nav map](round-10/nav-map.md): every screen on web and iOS, how you reach and leave it, its title and link;
  eight rules (push for content, sheets for tasks, one album rule, one entry point, title = row label, back keeps
  the page, links round-trip, no cross-tab jumps); fixes for areas B and C. A shared link table checked by both
  apps' tests.
- [Area A](round-10/area-a.md): Search, Release, Album, Artist, Review and Inbox. Navigation 6.42 → 8.29, overall
  8.42 → 8.46; web albums, songs and copies are pages, back keeps the search.

## Round 6, typography (2026-12-20)

- [Type scale](round-6/type-scale.md): ten roles on web (`type-*`) and iOS (`TypeRole`), the whole app
  swapped onto them, and a `bun test` check against raw sizes.
- [Area A](round-6/area-a.md): Search, Release, Album, Artist, Review and Inbox. Mean 7.5 → 7.58 over
  12 screens; title, then facts, then metadata, at most three sizes under the title on 8 of them.

## Round 5, hierarchy and layout (2026-12-20)

- [Area A](round-5/area-a.md): Search, Release, Album, Artist, Review and Inbox on web and iOS.
  Mean 7.33 → 7.5 over 12 screens; one filled action per screen, Apple Music's order on release
  and album screens.
- [Area B](round-5/area-b.md): Downloads, Requests, Wishlist, History, Playlists, Playlist import,
  Add music, Sign in and Pairing on web and iOS. Ready to check leads Downloads; one filled action
  per screen; wishlist rows show the album over its artist.

## Round 4 (2026-12-20)

- [Review](round-4/review.md): iOS Review list and detail, review-deleted, review-empty, web
  Review. Mean 6.8 → 7.6 over 5 screens; Review detail 6 → 8, web Review 7 → 8.

## Round 3 (2026-12-19)

Split across five parallel PRs, one file each, every screen in each scope graded from code and
fixed where it was below 8 and not blocked by an open PR:

- [Search, Review and Inbox](round-3/search-review-inbox.md): Inbox, Review, the Search family
  and web Album, 6.52 → 6.69 over 13 screens.
- [Soulseek](round-3/soulseek.md)
- [Settings and People](round-3/settings-people.md)
- [Explore and Profile](round-3/explore-profile.md)
- [Downloads and Account](round-3/downloads-account.md)

## Round 2 (2026-12-18)

Mean **6.65 → 6.73** over 45 screens (only the screens below changed). Graded from code first, then
screenshots. The CI shots confirmed the iOS grades.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Web Search home | 5→7 | 5→7 | 6 | 7 | 7 | 5→6 | 6 | 6→7 | library and server rows gone: covers first, one album-count link to Stats; Soulseek row only when it's down |
| Web Search results | 5→7 | 6 | 6 | 6→7 | 7 | 6 | 6 | 6 | "4 releases" alone; no "Artist" caption; sort, Ready and formats under one filter button on phones |
| Web Artist | 5→7 | 6→7 | 6 | 6 | 7 | 6 | 6 | 6 | no count sentence; tick instead of "In library" under every cover |
| iOS Release sheet | 4→6 | 6→7 | 5 | 6→7 | 7 | 6 | 7 | 6 | grid to one row (person, speed, Ready); one button; notes cut to a few words |
| iOS Search results | 5→6 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | "13 releases" alone, "Asking Soulseek…" |
| iOS History | 5→7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | "Added", "Failed", "In review"; no "Requested." prefix |
| Web History | 5→7 | 7 | 6 | 7 | 7 | 6→7 | 6 | 6→7 | same words as iOS: All, Added, Requests, Failed |
| Web Uploads | 5→7 | 7 | 5→6 | 7 | 7 | 6 | 6 | 6→7 | no file-count line, all-time footnote, "Last 30 days" or "Tap a day"; no card |
| Web Settings, sharing | 6→7 | 6→7 | 5→6 | 6 | 7 | 6 | 7 | 6→7 | flat rows, no cards; file count plus an icon Rescan |
WORST [(6.14, 'iOS Duplicates'), (6.14, 'iOS Inbox'), (6.29, 'iOS Review detail'), (6.29, 'iOS Search home'), (6.43, 'Web Album')]

### Changelog

- Web Search home: covers first; the library and server rows are gone, replaced by one album count
  that opens Stats. Soulseek shows only when it's down. Read `home-feed.tsx`.
- Search, web and iOS: "4 releases", "Asking Soulseek…", "Trying “…”"; no "from 9 people" and no
  "Artist" caption. On phones, sort, Ready now and formats sit under one filter button.
  Read `search-page.tsx`, `results/search-kinds.tsx`, `results/result-filters.tsx`, `SearchModel.swift`.
- Web Artist: no "3 albums in your library, 8 released"; a tick instead of "In library" under
  every cover. Read `artist-page.tsx`.
- iOS Release sheet: the six-cell grid is one row (person, speed, Ready) under a length and size
  line; Download is the only button; notes cut to a few words. Read `ReleaseView.swift`,
  `SearchComponents.swift`, `BestCopyButton.swift`.
- History, web and iOS: "Added", "Failed", "Stopped", "In review"; filters All, Added, Requests,
  Failed on both. Read `history-page.tsx`, `HistoryScreen.swift`.
- Web Uploads: no file-count line, all-time footnote, "Last 30 days" or "Tap a day"; the balance
  isn't boxed. Read `uploads-page.tsx`.
- Web Sharing: flat rows instead of three cards; the file count with an icon Rescan (index time on
  hover). Read `sharing-settings.tsx`.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-home-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-home-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-search-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-search-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-artist-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-artist-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-history-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-history-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-settings-sharing-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-settings-sharing-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-uploads-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-2/web-uploads-desktop-after.jpg?raw=true) |

### Worst left

iOS Inbox (server writes full-sentence notifications), iOS Duplicates (open PR #74 touches it),
iOS Review detail.

## Round 1 (2026-12-18)

Mean **6.27 → 6.65** over 45 screens (+0.38). PR #75.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | Top 3 problems (before) |
|---|---|---|---|---|---|---|---|---|---|
| iOS Explore | 6 | 8 | 7 | 7 | 7 | 7 | 6→8 | 7 | reason line under the hero; spinner on every launch (no cache); concert rows busy |
| iOS Search home | 4→5 | 6 | 7 | 7 | 6 | 6 | 5→7 | 6 | moon caption "First quarter, 63% lit"; three requests one after another; filler headline |
| iOS Search results | 5 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | "13 releases from 9 people"; "1,204,331 fans on Deezer"; moon-dot decoration |
| iOS Search, nothing found | 4→7 | 6 | 6 | 7 | 6 | 6→7 | 7 | 6→7 | title repeats the whole query; "0 releases from 0 people"; big moon, little else |
| iOS Album | 7 | 8 | 7 | 7 | 7 | 7 | 6 | 7 | no cache, loads every visit; "Similar to:" label; placeholder covers |
| iOS Artist | 5→7 | 7 | 7 | 6 | 7 | 7 | 6 | 6→7 | "3 in your library, 12 released, 6,120,000 fans"; Follow and Download missing side by side; no cache |
| iOS Release sheet | 4 | 6 | 5 | 6 | 7 | 6 | 7 | 6 | six-cell stat grid; three buttons; hidden sentence under the grid |
| iOS Downloads | 5 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | rows run to four lines; truncated "Mitski, for Maya, FLAC 24…"; request quote line |
| iOS Review detail | 4→5 | 6 | 6 | 7 | 7 | 6 | 7 | 6 | "Saves to … in /music, with cover art"; file name and kHz under every track; dense rows |
| iOS Requests | 5 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | four-line rows; status plus approver; quote line |
| iOS History | 5 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | "Added to the library in Untrue (2007)" repeats the title; long red failure words; quiet dates |
| iOS Inbox | 4 | 6 | 7 | 7 | 7 | 5 | 7 | 6 | full-sentence notifications; mixed row styles; long titles wrap |
| iOS Profile | 7 | 8 | 7 | 7 | 7 | 7 | 7 | 7 | "Explore listens to" repeats Explore; role caption; toggle in a nav list |
| iOS Library stats | 4→7 | 7 | 6→7 | 7 | 7 | 6→8 | 6 | 6→7 | totals as a sentence; quality caption repeats the rows; "Counted 30 min ago" row |
| iOS Library, no access | 3→8 | 6 | 6 | 7→8 | 6→7 | 5→7 | 8 | 6→7 | three-line permission sentence; Try again can't help; differs from web |
| iOS Soulseek | 6 | 6 | 7 | 7 | 7 | 7 | 7 | 7 | long stat list before the action; "Reachable on port 2234"; favourites below the fold |
| iOS Soulseek uploads | 4→5 | 8 | 7 | 7 | 7 | 6 | 7 | 7 | "Giving more than taking"; all-time footnote; "Last 30 days" repeats the picker |
| iOS Soulseek user | 5 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | files, folders and speed lines; bio paragraph; private-folders note |
| iOS Sign in | 4→6 | 7 | 7 | 7 | 7 | 7 | 8 | 7 | "Sign in with your Navidrome account."; "Checked by Navidrome, never stored"; host line |
| iOS Pairing | 4→5 | 6 | 6 | 7 | 6 | 7 | 8 | 6 | "Scan the code from Settings on the web."; "The camera shows here"; "Or type its address" |
| iOS Server | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | long addresses truncate; section labels; Trash stepper |
| iOS People | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | role captions; "7 people" label; - |
| iOS Duplicates | 5 | 6 | 6 | 6 | 7 | 6 | 7 | 6 | "3 found, 865 MB"; a path line on every copy; Remove 1 on every group |
| iOS Upgrades | 6 | 7 | 7 | 6 | 7 | 7 | 7 | 7 | Upgrade pill on every row; quality arrows dense; count line |
| iOS New releases | 6 | 7 | 7 | 6 | 7 | 7 | 7 | 7 | "Get it when it's out" pill; "Out in 4 days"; kind line |
| iOS Appearance | 8 | 8 | 8 | 8 | 7 | 8 | 8 | 8 | -; -; - |
| Web Search home | 5 | 5 | 6 | 7 | 7 | 5 | 5→6 | 6 | library and server stat rows on Search; no focal point on desktop; 1 MB bundle, then session, then data |
| Web Search results | 5 | 6 | 6 | 6 | 7 | 6 | 5→6 | 6 | two rows of pills; "4 releases from 9 people"; "Artist" caption |
| Web Downloads | 3→6 | 6→7 | 4→6 | 6→7 | 7 | 5→6 | 5→6 | 5→6 | section subtitle sentences; boxed cards; Decline and Approve both full buttons |
| Web Review | 4→6 | 7 | 6 | 7 | 7 | 6→7 | 5→6 | 6→7 | "needs a look before you import"; file name and kHz under every track; boxed card |
| Web Library stats | 5→8 | 6→8 | 3→7 | 7 | 7 | 5→8 | 5→6 | 5→7 | boxed stat tiles; boxed section cards; "Counted 30 min ago" line |
| Web New releases | 6 | 7 | 7 | 6 | 7 | 7 | 5→6 | 6→7 | "Get it when it's out" pill; placeholder art heavy; kind line |
| Web Artist | 5 | 6 | 6 | 6 | 7 | 6 | 5→6 | 6 | "3 albums in your library, 8 released"; small header art; Search Soulseek as the primary |
| Web Album | 7 | 7 | 6 | 6 | 7 | 6 | 5→6 | 6 | boxed card on desktop; two full-width buttons; narrow column |
| Web History | 5 | 7 | 6 | 7 | 7 | 6 | 5→6 | 6 | "Added to the library in Burial/Untrue"; filter words differ from iOS; dates quiet |
| Web Settings | 2→8 | 5→7 | 4→7 | 7 | 7 | 4→7 | 6→7 | 5→7 | a sentence under every row; grouped card; differs from iOS flat rows |
| Web Settings, account | 5→7 | 6 | 6 | 7 | 7 | 6 | 6→7 | 6→7 | blurb under the title; "2 devices , 1 elsewhere"; boxed account card |
| Web Settings, automation | 3→8 | 6→7 | 5 | 7 | 7 | 6→7 | 6→7 | 6→7 | blurb; a helper sentence under each switch; boxed card |
| Web Settings, people | 5→7 | 7 | 6 | 7 | 7 | 7 | 6→7 | 6→7 | blurb under the title; limit steppers crowd; - |
| Web Settings, sharing | 2→6 | 5→6 | 4→5 | 6 | 7 | 5→6 | 6→7 | 5→6 | five-line paragraph; a hint under every field; stacked cards |
| Web Soulseek | 3→7 | 5→7 | 3→7 | 7 | 7 | 5→8 | 5→6 | 5→7 | three-line "Look someone up…" paragraph; boxed stat tiles; differs from iOS |
| Web Messages | 7 | 7 | 6 | 7 | 6 | 7 | 5→6 | 6→7 | desktop helper "Pick a conversation, or start one…"; boxed panes; - |
| Web Rooms | 7 | 7 | 6 | 7 | 7 | 7 | 5→6 | 7 | boxed pane; Joined/Public labels; - |
| Web Uploads | 5 | 7 | 5 | 7 | 7 | 6 | 5→6 | 6 | "Sharing 15,902 files from your library"; all-time footnote; boxed card |
| Web Soulseek user | 6 | 7 | 6 | 7 | 7 | 7 | 5→6 | 6→7 | label/value pairs; bio; private-folders note |

### Speed

Web, phone, 150 ms per API request, first content in ms (h1 on screen and no skeletons):

| Page | Before | After, first visit | After, returning |
|---|---|---|---|
| Downloads | 699 | 674 | 514 |
| Library stats | 506 | 494 | 361 |
| Artist | 511 | 528 | 383 |
| Settings | 353 | 346 | 182 |
| Soulseek | 342 | 340 | 167 |

Main JS bundle 1,016 kB → 816 kB (310 → 261 kB gzip).

iOS (code review): Search home made three requests one after another, now one round trip;
Explore opened on a spinner every launch, now on its last copy while the new one loads.

### Changelog

- Web Settings: no sentence under each group or page title; flat rows instead of a card.
- Web Sharing, Downloads and Automation settings: field hints cut; kept the two safety facts
  (the real path stays hidden, UPnP changes the router).
- Web Soulseek: stats as flat rows, the three-line "Look someone up…" paragraph gone.
- Web Library stats: one big album count and flat rows instead of stat tiles; cards gone.
- Web Downloads: no section subtitle; requests and downloads as flat rows; Decline is an icon.
- Web Review: "1 track to look at" (as on iOS); no file name or kHz under every track.
- Web Account: "Signed in on 2 devices , 1 elsewhere" now "Signed in on 2 devices".
- Web speed: each page loads as its own chunk; the app starts from the last session, so data
  requests go out with `/session` instead of after it.
- iOS Library stats: totals as rows, no sentence or quality caption; recount in the toolbar.
- iOS Search home: no "First quarter, 63% lit" caption; loads in parallel.
- iOS Search: "Nobody's sharing it right now" and "Nothing on Soulseek"; no "0 releases from 0 people".
- iOS any screen you can't open: "No access", no pointless Try again.
- iOS Artist: just the fan count under the name. Sign in, Pairing, Uploads and Review lose a line each.
- iOS Explore: opens on the last copy (per account, cleared on sign out).

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-1/web-settings-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-1/web-settings-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-1/web-soulseek-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-1/web-soulseek-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-1/web-stats-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-1/web-stats-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-1/web-downloads-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-1/web-downloads-phone-after.jpg?raw=true) |

More: [all round 1 images](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-1).

### Worst left

Web Search home, iOS Release sheet (stat grid, three buttons), Web Search results (two rows of pills).
