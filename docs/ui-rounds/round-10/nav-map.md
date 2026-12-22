# Round 10, navigation and information architecture: the map and the rules (2026-12-22)

Audited from the code on main at c0997a34 (web `router.tsx`, every `navigate`/`Link`/`Dialog`; iOS `Router.swift`,
every `NavigationStack`, `navigationDestination`, `sheet`/`glassSheet`), then checked in the web harness and the
iOS demo screens. Aidan's IA decisions are fixed and not re-argued here: tabs Explore, Downloads, Soulseek and the
Search circle; Profile as a sheet from the avatar with settings inside; the web rail Search, Downloads, Review,
Soulseek with settings under the avatar.

## The rules

Borrowed from the HIG (Navigation, Sheets, Tab bars, Searching) and Apple Music. Every area follows these.

1. **Push to drill into content.** Album, artist, song, release (one person's copy), playlist, person, shelf, a
   download's check: each is a page you go back from, with a URL on the web. Never a sheet. (HIG Sheets: a sheet
   is for a task or a quick look; research rule 7.)
2. **Sheets for tasks and quick looks.** Add music, wishlist, inbox, hunt and download details, pairing, a note,
   passwords. A sheet closes at its top left (iOS: `xmark`, `role: .close`; web: the dialog's own close) or by a
   swipe down; Done at the top right only when the sheet edits something.
3. **One album rule.** Every album row anywhere opens the album's page, which shows it as in the library or as
   a release to get (Get best copy). Rows link through their cover and title; their own buttons and menus keep
   working.
4. **One entry point per feature.** A second entry is a shortcut to the same screen in the same presentation,
   never a second copy of it or a different way of showing it.
5. **The title is the row's label.** A pushed page's title (or its hero heading) is the label of the row that
   opened it, and it names the page in the next page's back button and in the long-press back menu.
6. **Back returns to the page as it was.** Scroll, filters, the search and its results survive a push and pop on
   both platforms. On the web, back is the browser's back plus an in-page back at the top left that names where
   you came from (`BackLink`, `lib/back.ts`), because an installed web app has no browser back.
7. **Links round-trip.** Each web route has one row in `ios/DeluneTests/Fixtures/links.json`, which says where
   the iPhone opens it. `web/test/nav-links.test.ts` checks every route in `router.tsx` is in the table and each
   row's link matches its route; `ios/DeluneTests/LinkTableTests.swift` checks the iPhone lands where the table
   says. A new route without a row fails CI.
8. **Cross-tab jumps only from links.** Inside the app, a page opens in the stack you're in (Explore pushes the
   album in Explore). Only a notification, widget or deep link switches tabs.

## The map

`push` = pushed page (web: a route), `sheet` = sheet or dialog, `menu` = popover menu. Leave: `back` (chevron and
edge swipe on iOS; in-page back and browser back on web), `close` (top-left close or swipe down), `tab` (pick a tab).

### Search (iOS Search circle; web `/`)

| Screen | Reached from | iOS | Web | Title | Link | Notes |
|---|---|---|---|---|---|---|
| Search home | tab / rail, brand mark | root | `/` | Search | `/` | recents, library, home feed |
| Results | submit | root (same stack) | `/?q=` | the query | `/?q=` | filters kept on back (fixed, A) |
| Release (a copy) | result row, song row | push, zoom | push `/?q=&copy=` (was a modal, A) | album name | `/?q=&copy=<id>&song=<path>` | web back used to leave the app |
| Album | album strip, recents, artist grid, radar, home feed, review, library rows | push, zoom | push `/album/<artist>/<title>` (was a dialog, A) | album title | same | iPhone opens the web path (fixed, A) |
| Artist | artist bubble, album/song/release artist link | push | push `/artist/<name>` | artist name | same | web had no back (fixed, A) |
| Song | album tracklist, song row | push | push `/song/<artist>/<title>` (was a dialog, A) | song title | `?album=&secs=` | |
| New releases | Explore header, home feed header, link | push | push `/radar` | New releases | `/radar` | |
| Stats | home feed "Your library" | push | push `/stats` | Your library | `/stats` | iPhone opened Search for `/stats` (fixed, A) |
| Hidden people | Filters menu | sheet (was a plain `.sheet`, A) | inline in filters | Hidden people | none | |
| Playlist import | paste a playlist link | root state | root state | playlist name | `/?q=<link>` | |
| Wishlist | bookmark in Search; Downloads ⋯ | sheet | sheet `/?wishlist` | Wishlist | `/?wishlist=true` | B: see below |

### Downloads (iOS tab; web rail Downloads and Review)

| Screen | Reached from | iOS | Web | Title | Link |
|---|---|---|---|---|---|
| Downloads | tab / rail | root | `/downloads` | Downloads | `/downloads` |
| Ready to check | Downloads header | push | rail Review `/review` | Ready to check / Review | `/review` |
| Review (one download's check) | Ready to check row | push, zoom | card on `/review` | album name | `/review` |
| Recently imported | Ready to check | rows open the album (push via Search tab, B) | rows open the album page (was a dialog, A) | album title | |
| Requests | Downloads header | push | section on `/downloads` | Requests | `/requests` → Downloads |
| Download / hunt detail | row | sheet | sheet | album name | none |
| Add music | "+" | Files picker | sheet | Add music | none |
| History | Downloads ⋯ | sheet | page `/history` (avatar menu, Downloads ⋯) | History | `/history` |

### Soulseek, Explore, Profile

| Screen | iOS | Web | Link |
|---|---|---|---|
| Soulseek: people, messages, rooms, uploads | tab root, sections | `/soulseek/*` | `/soulseek/...` |
| Person's shares, conversation, room | push | `/soulseek/users/<u>`, `/messages/<u>`, `/rooms/<r>` | same |
| Release from someone's shares | push | **modal** (`user-page.tsx`) | none |
| Explore | tab root | home feed on `/` | `/explore` |
| Pick | push | `/explore?pick=` → album page | same |
| Shelf | push | `/shelf/<id>` (no back) | `/shelf/<id>` (iPhone fixed, A) |
| Profile | sheet from the avatar | avatar menu → `/settings` | `/profile`, `/settings` |
| Settings sections | push inside the Profile sheet | `/settings/<section>` | `/settings/<section>` |
| Library pages (duplicates, tags, storage …) | push inside Profile | `/settings/library` panels | |
| Album from a library row | push inside Profile (#150) | album page | |
| Diary, diary album | push inside Profile | `/diary`, `/diary/<id>` | same |
| Saved playlists, one, missing | push inside Profile | `/playlists`, `/playlists/<id>`, `/missing` | same (iPhone fixed, A) |
| Inbox | sheet from the bell | menu from the bell | `/notifications` (iPhone only) |
| Identify | full-screen cover | none | `/identify` (iPhone only) |

## What was inconsistent

1. **Albums, songs and copies were sheets on the web and pushes on the iPhone.** The web album and song were
   dialogs from a provider (no URL, back left the page), the release a modal. Fixed in A.
2. **Back lost the search on the web.** Leaving results for an album or artist unmounted them; back asked
   Soulseek again from nothing and reset every filter. Back from the release modal left the app (it was never in
   history). Fixed in A: the search is kept outside the page (`lib/use-search.ts`), filters per search
   (`lib/remembered.ts`), the copy is a URL.
3. **Pushed web pages had no back.** Artist, album, song, release, radar, stats, shelf: in an installed web app,
   a dead end. A adds `BackLink` (and `PageFrame`'s `back`) on its pages; B and C put it on theirs.
4. **Web links didn't round-trip to the iPhone.** `/album/<artist>/<title>`, `/song/...`, `/stats`, `/playlists/...`,
   `/shelf/<id>` and `/?q=` all opened Search's home; widgets wrote `/album?artist=&title=`, which the web
   doesn't have. Fixed in A, with the shared table and tests.
5. **Each iPhone stack had its own copy of Search's pages.** Explore, Profile (#150) and Identify each switched
   over `SearchRoute` with different gaps (Explore had no Stats, Identify no song). A adds one
   `SearchDestination` / `.searchDestinations()`; Profile's switch moves to it with C (below).
6. **Recently imported was an album dialog on the web, the album on the iPhone.** Fixed in A (rule 3).
7. **Pushed pages had no navigation title on the iPhone** (album, release, song, new releases), so the next back
   button said "Back" and the long-press menu had blank rows. Fixed in A with `.backTitle(_:)`.
8. **Inbox sheet had no close** on the iPhone, only the swipe. Fixed in A (top left).
9. **Notifications with a query** (`/explore?pick=`) lost it on the web (`navigate({ to })`). Fixed in A (`href`).
10. Open for B and C, below.

## Fixes for area B (Downloads, Wishlist, History, Requests, Playlists, Add music, Sign in, Pairing)

1. **Downloads "+" for Add music (#88).** One glyph in the same place on both: a "+" icon button at the top right of
   Downloads, labelled "Add music" for screen readers. Web: drop the filled pill and its label (`UploadButton`),
   keep the sheet it opens. iPhone: already a "+" that opens Files; keep it.
2. **Downloads stack takes Search's pages.** Switch `DownloadsNavigation.path` from `[DownloadsRoute]` to
   `NavigationPath`, add `.searchDestinations()`, and make Review's `ImportedRow` (and the download and hunt
   sheets' album links) push the album in Downloads instead of `Router.go(.album)`, which jumps to the Search tab
   (rule 8). `ReviewView.close` removes by value today; keep a small helper for that.
3. **History is content, so it's a push on both.** iPhone: a push in Downloads (from ⋯) instead of an app-level
   sheet; web keeps `/history` and gets `PageFrame back={{ to: "/downloads", label: "Downloads" }}`.
4. **One wishlist.** Web Downloads ⋯ → Wishlist navigates to Search to open it. Make `?wishlist` a root search param
   (or a sheet held by the shell) so it opens over the page you're on, as on the iPhone.
5. **Web History, Playlists:** use `BackLink`/`PageFrame back` (Playlists' own `Back` becomes it); every album row
   already opens the album page through `useMusicViews().openAlbum`, which now navigates.
6. **Requests:** iPhone pushes a Requests page; the web shows a section. Fine as is (the web page is wide enough);
   `/requests` lands on Downloads on both.
7. **Sheets close at the top left** (web wishlist, add music, hunt and download sheets): move the close button
   from the top right, or rely on swipe-down plus Escape, per rule 2.

## Fixes for area C (Soulseek, Settings, People, Library, Explore, Profile, Stats, Diary)

1. **Profile stack:** replace `SettingsView`'s own `SearchRoute` switch (#150) with `.searchDestinations()`. Push
   inside the Profile sheet is right (rule 1: drilling in; Apple Music pushes inside its account sheet too); the
   switch was the only inconsistency. Left for C because #159 is still open on `SettingsView.swift`.
2. **Release from someone's shares on the web** (`user-page.tsx`) is still `ReleaseModal`. Make it a push like
   Search's: a `?copy=` on `/soulseek/users/<u>` rendering `ReleasePage`, then delete the modal.
3. **Explore's "In your library" status** calls `router.go(.album)`, jumping to the Search tab. Push
   `SearchRoute.album` in Explore's own path (rule 8).
4. **Stats title:** the row says "Your library" and the page says "Your library" (fine), but `pageLabel` and the
   iPhone call it Stats internally; keep the visible label "Your library" everywhere.
5. **Web pushed pages without back:** `/shelf/<id>`, `/stats`, `/diary/<id>` (has its own), `/soulseek/users/<u>`:
   use `BackLink` / `PageFrame back`.
6. **Settings on the web** has its own back ("All settings"); keep it, but name the section it came from, as
   `BackLink` does.
7. **Inbox on the web is a menu, a sheet on the iPhone.** A popover from the bell is the desktop equivalent of the
   sheet; keep it. Its items now navigate with `href`, so query links work.

## Not changed (Aidan's decisions)

The tab set, the avatar-to-Profile sheet, the rail entries, Review as a rail entry on the web and as Ready to
check in Downloads on the iPhone, Soulseek search in the Search circle.
