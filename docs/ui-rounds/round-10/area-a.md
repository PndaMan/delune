# Round 10, navigation: Search, Release, Album, Artist, Review, Inbox (2026-12-22)

The rules and the whole app's map are in [nav-map.md](nav-map.md). Graded from code first (every way in and
out of each screen, its title, its link, what back keeps), then web Playwright runs that tap through (phone
390×844 and desktop 1440, mocked API, 150 ms) and the iOS demo screens from CI.

Columns, 1–10: **Navigation** the rules in nav-map.md; **Overall** the full rubric (Verbosity, Hierarchy, Visual
polish, Controls, States, Consistency, Speed). Navigation mean over these 12 screens **6.42 → 8.29**; overall
**8.42 → 8.46**.

| Screen | Navigation | Overall | What changed |
|---|---|---|---|
| Web search | 5→8.5 | 8.5→8.5 | Back from an album, artist or copy found nothing: the results unmounted, Soulseek was asked again from nothing and every filter reset. Now the search lives outside the page (one at a time, kept 15 minutes once done, still streaming while you're away) and the filters, sort and list are kept per search, so back is instant with the scroll where it was |
| Web release | 4→8.5 | 8.5→8.5 | A modal with no URL: browser back left the app, a reload lost it, and the iPhone pushes the same screen. Now a page pushed over the results (`/?q=…&copy=<id>`, `&song=` for one song) with back at the top left naming Search, and Escape; the results stay mounted underneath |
| Web album | 5→8.5 | 8.5→8.5 | Every album row opened a dialog from a provider, with no URL, while the library rows opened a page: two presentations of one screen. Now every row opens the page `/album/<artist>/<title>`, and songs open `/song/…` the same way. Album tiles and the search strip are links, so they preload on hover |
| Web artist | 6→8.5 | 8→8.5 | No way back in an installed web app; discography tiles were buttons. Now `BackLink` names where you came from (Search when opened from a link) and the tiles are links |
| Web review | 6→8.5 | 8.5→8.5 | Recently imported opened a dialog about the album with its own album button inside. Now the row opens the album, with Find another copy and Remove under ⋯, as on the iPhone |
| Web notifications | 7→8 | 8→8 | An item linking with a query (`/explore?pick=`) lost it; items now navigate by `href` |
| iOS release | 7.5→8.5 | 8.5→8.5 | No navigation title, so the next page's back said "Back" and the long-press menu had a blank row; now named by the album (`backTitle`) |
| iOS album | 7→8.5 | 8.5→8.5 | Web album links (`/album/<artist>/<title>`), shared or from a notification, opened Search's home; widgets wrote a link the web doesn't have. Both now use the web's path, and the album names itself for back |
| iOS artist | 8→8.5 | 8.5→8.5 | Explore, Profile and Identify each had their own copy of Search's pages, with different gaps; now one `SearchDestination` |
| iOS review | 7→7 | 8.5→8.5 | Unchanged: Recently imported still jumps to the Search tab for the album because Downloads' stack is typed; the fix is listed for B |
| iOS search | 7.5→8.5 | 8.5→8.5 | `/?q=`, `/stats`, `/song/…` links open the search, Stats or the song instead of Search's home; Hidden people is the app's sheet (toasts show on it) |
| iOS inbox | 7→8.5 | 8.5→8.5 | The sheet had no close, only the swipe; close at the top left |

## Every way in and out

| Screen | Ways in | Presentation | Leave | Title | Link |
|---|---|---|---|---|---|
| Search results | tab/rail, submit, a recent, a link | root | clear (×), tab | the query | `/?q=` both |
| Release | result row, song row | push (zoom on iOS) | back, swipe, Escape (web) | album name | `/?q=&copy=` (web) |
| Album | album strip, recents, artist tiles, radar, home feed, review, library rows, links | push | back | album title | `/album/<artist>/<title>` both |
| Artist | artist bubble, any artist link | push | back | artist name | `/artist/<name>` both |
| Song | tracklist, song row | push | back | song title | `/song/<artist>/<title>` both |
| Review | rail (web), Ready to check (iOS) | root (web), push (iOS) | rail/back | Review / album | `/review` both |
| Inbox | bell | menu (web), sheet (iOS) | outside tap, close, swipe | Notifications | `/notifications` (iOS) |

## Decisions taken

- Web albums, songs and copies are pages, not dialogs: they're content you drill into (HIG; research rule 7), the
  iPhone already pushes them, and pages give back, reload and share for free. The album and song dialogs are gone.
- A copy is a page over the search it came from (`?copy=`), not a route of its own: it keeps the search's
  context (the pasted link, the artwork hints) and the results stay mounted underneath for an instant back.
  A reload of a copy whose search is gone shows the results.
- The web keeps one search at a time outside the page, for 15 minutes after it finishes. A new query replaces
  it; clearing the field stops it. Try again asks Soulseek afresh.
- Back on the web is an in-page chevron naming the page you came from (from history keys, kept for the tab), or
  the screen's section when opened from a link: Apple's back button, and the only back in an installed web app.
- Album pushes stay inside the Profile sheet on the iPhone (#150): drilling in is a push wherever you are, as in
  Apple Music's account sheet. Only the duplicate route switch was wrong; its swap to `.searchDestinations()` is
  left to C because #159 has `SettingsView.swift` open.
- Widgets write the web's album path (`delune://open/album/<artist>/<title>`); the iPhone still reads the old
  query form.
- One link table (`ios/DeluneTests/Fixtures/links.json`) for both apps' tests, read by the web test from the
  repo and by the iPhone's from its fixtures folder.
- Inbox stays a menu from the bell on the web (a popover is the desktop's sheet) and a sheet on the iPhone.

## Worst left

1. iOS Recently imported and download sheets jump to the Search tab for an album (B, nav-map.md).
2. The web release from someone's shares is still a modal (C).
3. The rail doesn't light Search on album, artist and song pages; the iPhone keeps them in the tab you're in.

## Shots

Web, night. iOS shots from CI are linked in the PR.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-a/search-back-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-a/search-back-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-a/search-copy-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-a/search-copy-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-a/search-album-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-a/search-album-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-a/artist-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-a/artist-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-a/review-imported-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-a/review-imported-phone-after.jpg?raw=true) |
