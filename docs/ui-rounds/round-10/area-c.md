# Round 10, navigation: Soulseek, Settings, People, Library, Explore, Stats, Diary (2026-12-22)

The rules and the app's map are in [nav-map.md](nav-map.md); this is area C's list from it. Graded from code
first (every way in and out, title, link, what back keeps), then web Playwright runs that tap through (phone
390×844 and desktop 1440, mocked API, 150 ms) and the iOS demo screens from CI.

Columns, 1–10: **Navigation** the rules in nav-map.md; **Overall** the full rubric (Verbosity, Hierarchy, Visual
polish, Controls, States, Consistency, Speed). Navigation mean over these 13 screens **6.12 → 8.46**; overall
**8.23 → 8.46**.

| Screen | Navigation | Overall | What changed |
|---|---|---|---|
| Web person (`/soulseek/users/<u>`) | 5→8.5 | 8→8.5 | Pushed under the Soulseek title, tabs and sharing bar: two titles and no back in an installed web app. Now a page of its own named by the person, with back naming where you came from (Soulseek, Messages' person, Stats …) |
| Web release from someone's shares | 4→8.5 | 8→8.5 | A modal with no URL: back left the page, a reload lost it, and the iPhone pushes it. Now `?copy=<folder>` pushes the same release page as Search's, back names the person, and their shares stay mounted underneath with the filter and open folders as they were. The modal is gone from the app |
| Web stats | 6→8.5 | 8.5→8.5 | No back; back elsewhere called it "Stats" while its row says "Your library". Back to Search, and "Your library" everywhere |
| Web shelf | 5→8.5 | 8→8.5 | No back, and a title skeleton until the shelf loaded. Back to Search; the row passes its name, so the title shows at once and names the page in the next back |
| Web diary album | 7→8.5 | 8→8.5 | Its own back link (no history, a smaller hit area); the cover and title now open the album (rule 3), and back shows while loading too |
| Web settings section | 6.5→8.5 | 8→8.5 | Back sat under the title and always said "All settings". Now at the top left like every pushed page, naming Settings or the page a link came from |
| Web avatar menu | 6→8 | 8→8 | Two rows opened Settings. The name row now opens Account, as the iPhone's Profile header does |
| iOS Explore pick, In your library | 6→8.5 | 8.5→8.5 | Jumped to the Search tab for the album; now pushes it in Explore (rule 8) |
| iOS Soulseek release | 6→8.5 | 8.5→8.5 | The copy's artist link pushed a route the Soulseek stack didn't know, so it did nothing; the stack now takes Search's pages |
| iOS stats | 7→8.5 | 8.5→8.5 | No navigation title, so the next back said "Back"; named "Your library" |
| iOS diary album | 7→8.5 | 8.5→8.5 | The cover and title open the album, in Profile's stack |
| iOS account | 7.5→8.5 | 8.5→8.5 | Row "Account", page "Your account"; both say Account now (web too) |
| iOS settings links | 6.5→8.5 | 8.5→8.5 | `/settings/<section>` opened Profile's top; now that section in Profile (`/settings/library` still opens Upgrades) |

Checked and left: Soulseek people, messages, rooms, uploads (push on iOS, routes on the web, titles match), People
and Person, Library pages (album rows already open the album), Connections, Inbox (menu on the web, sheet on iOS).

## Every way in and out

| Screen | Ways in | Presentation | Leave | Title | Link |
|---|---|---|---|---|---|
| Person | People, Messages, Rooms, Uploads, Stats, a copy's ⋯ | push | back | their name | `/soulseek/users/<u>` (iOS: Soulseek tab, their page) |
| Their shared album | a folder in their shares | push | back, Escape (web) | album name | `/soulseek/users/<u>?copy=<folder>` (iOS: their page) |
| Stats | Search home feed "Your library" | push | back | Your library | `/stats` |
| Shelf | Explore / home feed shelf title | push | back | shelf name | `/shelf/<id>?title=` |
| Diary album | Diary row | push | back | album name | `/diary/<id>` (iOS: Profile) |
| Settings section | Settings list, avatar menu name row (Account), links | push (phone), pane (desktop) | back | the row's label | `/settings/<section>` (iOS: that section in Profile) |

## Decisions taken

- A shared album is a page over the person's shares (`?copy=<folder path>`), like Search's copies: content you drill
  into gets a URL and back. It's fetched before the push (the row shows the spinner), so the page opens full.
- The person page drops the Soulseek header, tabs and sharing bar: it's pushed, so its title is the person and
  its back says where you came from, as on the iPhone.
- Back labels follow the row that opened a page: "Your library" for Stats, the person, conversation or room for
  Soulseek pages, and the section name for settings sections.
- Shelves carry their name in the link (`?title=`), so the page and the next back are named before it loads.
- The avatar menu's name row opens Account instead of a second way into Settings (rule 4), matching the iPhone.
- Account is "Account" on both platforms: the row's label wins (rule 5).
- iPhone `/settings/<section>` links open that section in Profile; names it doesn't have open Profile's top.
- The diary album's cover and title open the album; the stars stay where they are.

## Worst left

1. iOS `/soulseek/users/<u>?copy=` opens the person, not the album (the iPhone fetches copies by tapping only).
2. The web person page on desktop has no Soulseek tabs above it; the rail's Soulseek entry is the way back to them.

## Shots

Web, night. iOS shots from CI are linked in the PR.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/user-copy-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/user-copy-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/user-copy-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/user-copy-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/user-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/user-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/settings-section-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/settings-section-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/stats-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/stats-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/shelf-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/shelf-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/diary-album-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-10-nav-c/diary-album-phone-after.jpg?raw=true) |
