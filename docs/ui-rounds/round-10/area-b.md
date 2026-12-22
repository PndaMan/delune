# Round 10, navigation: Downloads, hunts, Wishlist, History, Requests, Playlists, Add music (2026-12-22)

The rules and the whole app's map are in [nav-map.md](nav-map.md); this is area B's list from it. Graded from
code first (every way in and out of each screen, its title, its link, what back keeps), then web Playwright runs
that tap through (phone 390×844 and desktop 1440, mocked API, 150 ms) and the iOS demo screens from CI.

Columns, 1–10: **Navigation** the rules in nav-map.md; **Overall** the full rubric (Verbosity, Hierarchy, Visual
polish, Controls, States, Consistency, Speed). Navigation mean over these 17 screens **6.50 → 8.26**; overall
**8.24 → 8.32**.

| Screen | Navigation | Overall | What changed |
|---|---|---|---|
| Web downloads | 6→8.5 | 8→8.5 | Add music was a filled pill with a label beside ⋯, the iPhone a "+": now one "+" glyph in the same place on both. Rows opened the album only from the cover; now cover and title, as real links |
| Web history | 5→8.5 | 8→8.5 | No back in an installed web app, and back from an album reset the filter to All. Now back names Downloads (or where you came from), and the filter and whose history are in the link (`/history?show=imported&who=maya`), so back, reload and a shared link keep them |
| Web wishlist | 6→8.5 | 8.5→8.5 | Downloads ⋯ → Wishlist left Downloads for Search to open it. Now `?wishlist` belongs to the app, not Search: the sheet opens over whichever page you're on, as on the iPhone, and closes at its top left. Every album row in it, and in its search, opens the album through cover and title; leaving for an artist or album no longer closes the sheet first, so back brings it back |
| Web playlists | 6.5→8.5 | 8.5→8.5 | Playlists had no back; a playlist and its Missing page had their own links that always went to a fixed page. Now `BackLink` on all three, and Missing's back names the playlist (pages can name themselves for back: `useNameForBack`) |
| Web add music | 7→8 | 8→8 | Close moved to the top left |
| Web best copies | 5.5→8 | 8→8 | A hunt's cover and title did nothing; now they open the album (a release to get, with Get best copy) |
| Web requests | 5.5→8 | 8→8 | Same for requests; Approve, Decline and Remove keep their own taps |
| iOS downloads | 7→8.5 | 8.5→8.5 | The stack was typed to Downloads' own pages, so nothing in it could push an album. Now a `NavigationPath` with `.searchDestinations()`: albums, artists and songs open inside Downloads |
| iOS ready to check | 6.5→8.5 | 8.5→8.5 | Recently imported's rows jumped to the Search tab for the album (rule 8). Now they push it in Downloads, and back returns to Ready to check |
| iOS history | 5.5→8.5 | 8→8.5 | A sheet with no close, and its rows did nothing. History is content, so it's a page pushed from Downloads ⋯ (and `/history` links land there); rows open their album in place, the filter survives back, and it gets pull to refresh |
| iOS wishlist | 6→8.5 | 8.5→8.5 | No close, only the swipe; rows did nothing. Close at the top left; rows push the album inside the sheet. A `?wishlist` link opens it over the tab you're in instead of switching to Search |
| iOS requests | 6.5→8 | 8→8 | Rows open the album in Downloads; Approve is its own button beside it |
| iOS download sheet | 6.5→8 | 8.5→8.5 | Close moved to the top left; the cover and title open the album, pushed in Downloads behind the sheet |
| iOS hunt sheet | 6.5→8 | 8.5→8.5 | Same; opened from a saved playlist (Profile), the album pushes in Profile's stack instead |
| Sign in, pairing | 8→8 | 8→8 | Unchanged: Cancel at the top left, one way through |
| Identify | 8.5→8.5 | 8.5→8.5 | Unchanged: full-screen cover, close at the top left, its own stack with Search's pages (A) |
| Playlist import | 8→8 | 8→8 | Unchanged: a state of Search's root, link `/?q=<link>`; saving opens the playlist |

## Every way in and out

| Screen | Ways in | Presentation | Leave | Title | Link |
|---|---|---|---|---|---|
| Downloads | tab / rail | root | tab | Downloads | `/downloads` both |
| Add music | "+" | sheet (web), Files picker (iOS) | close top left, Escape, swipe | Add music | none |
| Wishlist | Search's bookmark, Downloads ⋯, links | sheet over the page you're on | close top left, swipe, Escape | Wishlist | `?wishlist=true` on any page, both |
| History | Downloads ⋯; avatar menu (web) | push | back | History | `/history?show=&who=` (web), `/history` → Downloads › History (iOS) |
| Requests | Downloads header (iOS), section (web) | push / section | back | Requests | `/requests` → Downloads |
| Download, hunt detail | row (iOS) | sheet | close top left, swipe | album name | none |
| Album from any of these rows | cover and title | push in the stack you're in | back | album title | `/album/<artist>/<title>` |
| Playlists, playlist, missing | avatar menu (web), Profile (iOS) | push | back, naming the page before | Playlists / its title / Missing | `/playlists/...` |

## Decisions taken

- History is content, so it's a page on both, pushed from Downloads ⋯ on the iPhone (it was an app-level sheet).
  The web keeps its second entry in the avatar menu: the same page, the same presentation (rule 4).
- The web's wishlist is one sheet held by the app shell (`?wishlist` on the root route), opened over the page
  you're on. The iPhone does the same for links instead of switching to Search first.
- Downloads' "+" is a plain glyph button beside ⋯, not filled: the screen's one filled action stays the row's
  next step (Review), and the iPhone's toolbar "+" is a plain glass glyph too.
- Album rows link through cover and title together (one link), so a row's own buttons and menus keep working.
  Rows still on their way (placeholder wishes) stay plain: there's nothing to open yet.
- Download and hunt sheets keep their place (a row opens its sheet, a task: pause, pick a copy); the sheet's
  header opens the album, pushed in the stack behind it, as nav-map.md asked. A hunt sheet over a saved playlist
  pushes in Profile, where that playlist is.
- History's filter and person are in the web link (`?show=`, `?who=`), replaced rather than pushed, so back leaves
  History instead of stepping through filters. "All" and "you" stay out of the link.
- A pushed page can name itself for the next page's back button (`useNameForBack`) when its path doesn't say
  (a saved playlist's title); everything else still goes by path.
- Closing a check by job id on the iPhone: the stack now holds Search's pages too, so each check notes its depth
  when it shows, and closing pops back to under it.

## Worst left

1. The web avatar menu still lists History, the iPhone's Profile doesn't; fine by rule 4, but Aidan may want one.
2. Download rows on the iPhone open their sheet, not the album (the sheet's header does); the web's row opens the
   album and keeps the files under ⋯. Both follow the map, but they differ.
3. Add music's upload progress is still a bar; out of scope for navigation.

## Shots

Web, night. iOS shots from CI (`imported-album`, `history`, `wishlist`, `download-sheet`, `hunt-free`) are linked in
the PR.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/downloads-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/downloads-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/downloads-wishlist-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/downloads-wishlist-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/history-back-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/history-back-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/hunt-row-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/hunt-row-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/playlists-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/playlists-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/downloads-add-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-b/downloads-add-phone-after.jpg?raw=true) |
