# Round 11, general check A (consistency): web (2026-12-22)

Every web screen walked at phone 390 and desktop 1440, in night and blue hour, in the shared harness (115 shots
before, the same after), then read from code for the states the harness doesn't reach. Each screen was compared
with its iOS twin, read from `ios/Delune`. The question each time: does the same thing look and behave the same
everywhere?

The leftovers PR (#164) owned `best-copy.tsx`, `hunts-section.tsx`, `requests-section.tsx` and
`downloads-page.tsx` this round, so the fixes for those four files went in after it merged ("After #164").

## What was inconsistent, and what changed

| # | Where | Inconsistent | Now |
|---|---|---|---|
| 1 | Search home, Explore shelves, Recently added, Out now, New releases, search's album strip, artist page, shelf page | Seven hand-rolled album tiles: 120, 140 and 152 wide; the artist page's titles regular, everyone else's medium; in the library shown as a tick after the year on the artist page and as the cover's tick elsewhere; the search strip spaced artist and year apart with no comma | One `AlbumTile` (and `ArtistTile`): square cover, title, one detail line (artist, or `Artist, 1997`), state on the cover. Shelves are 148 wide, as iOS `CoverSize.shelf` |
| 2 | Artist, shelf, new releases, search's artists | Four tile grids (3, 4, 5 and 6 across, gaps 12 and 16) | One `TileGrid`: 2 across on a phone, 3, 4, then 6 |
| 3 | Every list row | Row covers at 40, 44, 48, 56 and 64, with 10 and 14 corners | Two roles, as iOS `CoverSize`: `cover-row` 56 and `cover-small` 48, both with the small-cover corner (iOS `Radius.lg`). Skeleton rows use the same sizes |
| 4 | Album row links, history, wishlist | Art to text 16 on some rows, 12 on others (round 8 says 12) | `gap-inline` (12) in `AlbumRowLink`, so every album row gets it |
| 5 | Out now, Concerts, search strip, Songs, Copies on Soulseek, artist sections, new releases groups, uploads, stats, diary, a saved playlist, SoundCloud | Section titles hand-rolled 13 ways: two at `type-title` forced to 20 px (smaller than their neighbours), others with 12, 16 or 24 below, the count beside or pushed right | `SectionHeader` everywhere, which now takes a `detail` (a count, a total) and an `action` |
| 6 | Shelf page | Its title was a sheet title (`type-title`) under a back link; every other pushed page uses `type-display` | Display, like Artist, New releases, History |
| 7 | New releases, Diary | New releases had no back (it's pushed from Search's shelf); Diary had none while Playlists, its neighbour in the avatar menu, did | Both have `PageFrame back` |
| 8 | Album and song pages | The page had no `h1` (the body's heading was an `h2` from its dialog days) | `h1` |
| 9 | Album vs release | The same thing, an album, in two looks: the album page had a 208 cover, a 40 pill and 40 round buttons; the release a 300 cover, a 48 bar and a 48 square ⋯. iOS draws both with one hero | The album takes the release's hero on a phone (300 cover) and both share `Button size="action"` (48, 14 corner) with `size="icon-action"` beside it. Review's Import and Add music's Add use the same size |
| 10 | Release page | Its back button was a copy of `BackLink` | `BackLink` |
| 11 | Six section-failed states (Services, Health, library checks, a settings panel, the review report, Bandcamp purchases) | Three looks: a red tinted box, a centred red line, a flat line; Try again with and without its icon | `SectionError`: the reason in red where the rows would be, Try again with ↻, no box. The page-level failure stays `ErrorState` |
| 12 | In-section empties (messages, rooms, uploads ×3, search's artists, filters, tracklist, storage) | Centred or not, 13 to 15 px, some with a full stop ("Nobody in this period.") | `EmptyLine`: one quiet line, no full stop. Pages with nothing keep `EmptyState` |
| 13 | Search kinds, History, Uploads period, Soulseek sections | Four "pick one" controls: bordered pills (two kinds), a bordered track, and boxed tabs | One `Segmented`, iOS's segmented look (a quiet track, the choice raised). Soulseek's sections are links with the same look and share a phone's width. Search's kinds lost their icons, as iOS has none |
| 14 | Soulseek, Messages, Rooms | Three hand-rolled fields at 40 and 48, with the hairline edge round 7 moved fields off (fields take `--input`, 3:1) | `Input` with `FIELD` (48), next to 48 buttons |
| 15 | People | The person page drew a rounded square; Messages and Storage used `Avatar` in the accent; Soulseek, Uploads and Blocked hand-rolled a neutral circle | One `Avatar`, round and neutral everywhere (round 7: avatars are ink) |
| 16 | Icons | Get best copy was ↓ on the album and a medal in the release's ⋯; Undo was ↶ on Search and ↺ in Health; "open elsewhere" was ↗ (Bandcamp, SoundCloud) and the box-arrow (Navidrome, Bandcamp's hunt); ⋯ was two components; Remove from a list was a bin on Review's recently imported | ↓ `ArrowDownToLine` for Get; `Undo2`; `ExternalLink`, before its label; `Ellipsis`; `CircleMinus` for Remove (iOS `minus.circle`), the bin only for Delete |
| 17 | Settings, notifications | Sparkles (the "AI" glyph) for Automation and for new releases | Automation is a cog (iOS `gearshape.2`), a new release a note (iOS `music.note`), a free FLAC ↓ in a circle (iOS `arrow.down.circle`) |
| 18 | Artist vs album | "Search Soulseek" on the artist, "Find on Soulseek" on the album, for the same glyph and action; 36 vs 40 buttons | "Find on Soulseek", 40 on the artist, `icon-action` on the album |
| 19 | Diagnostics | An uppercase overline | The settings group label style (footnote, semibold) |
| 20 | Artist page | SoundCloud sat in a bordered card | Flat, under a `SectionHeader`, like every other section |
| 21 | ⋯ menus | Removal sometimes straight after an action, sometimes after a line; the wishlist led with its quality radios | One order: the row's actions, then choices, then removal after a line |
| 22 | Toasts | Library tools explained themselves ("Fixed Untrue. Undo is under Recent changes.", "Ignored. It won't come up again.") | A word or two: "Fixed Untrue", "Ignored", "Undone" |
| 23 | Messages, Rooms | No loading or failed state: the list was blank until the overview arrived, and stayed blank if it failed | Skeleton rows, then `SectionError` with Try again |
| 24 | Type and spacing drift | `watch-rows.tsx` (18) and `playlist-import.tsx` (10) still had raw sizes; `library-health-panel.tsx` five half steps | Swapped by the round 6 and 8 tables; their baseline lines are gone |

Wording kept, because it's already one verb per meaning: **Get** is delune finding the best copy (Get best
copy, Get, Get anyway, Get all); **Download** is one person's copy you picked (Release); **Find** is a search you
start yourself (Find on Soulseek, Find another copy, Find a better copy). **Remove** takes something off a list,
**Delete** loses files.

### After #164 (done once the leftovers PR merged)

- `downloads-page.tsx`, `requests-section.tsx`, `hunts-section.tsx`: row covers are `cover-row` (56, the
  small-cover corner) instead of hand-rolled `size-14 rounded-xl`; the row gap was already `gap-inline` from #164;
  the request row's Remove is `CircleMinus`, not the bin.
- `best-copy.tsx` takes `size="action"`, and the album page's `[&_[data-slot=button]]` overrides are gone.
- Last.fm says **Unlink**, like ListenBrainz, Bandcamp and the iPhone. Disconnect is kept for a server.
- The last spacing baseline line (`app-shell.tsx`: the rail's half-step gap is `gap-2`, its width an opt-out) and
  the empty type baseline are gone, so both scales hold for every file.

## Pattern library

| Pattern | Use | Web | iOS |
|---|---|---|---|
| Page title | every root and pushed page | `PageFrame` (`pages/placeholder-pages.tsx`), `type-display`; `back` for pushed pages | `PageTitle`, `.detailPage` |
| Back | top left of a pushed page | `BackLink` (`components/back-link.tsx`) | system back, `.backTitle` |
| Section title | a section in a page | `SectionHeader` (`components/section-header.tsx`): `to` for a chevron link, `detail`, `action` | section headers in `SettingsKit` / `FlatRow` lists |
| List row | album, download, request, person | cover or `Avatar`, `type-row-title` title, `type-detail` muted detail, trailing control; `AlbumRowLink` (`components/album-row-link.tsx`) for the cover and title | `FlatRow` (`UI/Components/FlatRow.swift`) |
| Row art | leading a row | `cover-row` 56, `cover-small` 48 (`index.css`) | `CoverSize.row`, `CoverSize.small` |
| Tile | an album or artist in a shelf or grid | `AlbumTile`, `ArtistTile`, `TileRow`, `TileGrid` (`components/album-tile.tsx`) | `CoverArt` with `CoverSize.shelf` |
| Person | anywhere a person shows | `Avatar` (`components/profile-menu.tsx`) | `AvatarView` |
| Primary action | one per screen | `Button size="action"` (+ `size="icon-action"` beside it) | `.glassProminent`, `.controlSize(.large)` |
| Pick one | filters, periods, sections | `Segmented` (`components/segmented.tsx`) | `.pickerStyle(.segmented)` |
| Field | a page's own field | `Input` with `FIELD` (`components/ui/input.tsx`) | `TextField` in the glass field |
| Page empty / failed / loading | the whole page | `EmptyState`, `ErrorState`, `LoadingState` (`components/empty-state.tsx`) | `EmptyState`, `ErrorState`, `LoadingState` (`StateViews.swift`) |
| Section empty / failed | one section of a page | `EmptyLine`, `SectionError` (`components/empty-state.tsx`) | `ReasonLine` |
| ⋯ menu | a row's or page's other actions | `Ellipsis` in a ghost icon button; actions, then choices, then removal after a separator | `Menu` with `ellipsis` |
| Toast | results elsewhere, Undo, errors | `toast`, `undoable` (`lib/toast.ts`) | `Toasts.shared` |
| Sheet | tasks and quick looks | `Dialog` with close at the top left (wishlist, add music, pairing) | `glassSheet` |

## iOS mismatches (for the iOS agent)

Read from code; none changed here.

1. Remove vs Delete glyphs: `SearchHome.swift:74`, `UnplayedSettings.swift:131`, `SavedPlaylistView.swift:171`,
   `IdentifiedShelf.swift:27` and `DiaryView.swift:59` use `trash` for "Remove"; elsewhere Remove is
   `minus.circle` and `trash` means Delete.
2. Inbox: concerts have no symbol (`InboxView.symbol` falls to `bell`); the web uses a ticket, as iOS Settings does
   for Concerts.
3. Diary is `star` in Settings and in the inbox; star means a favourite or a rating everywhere else. The web uses
   an open book; `book` would match.
4. Bandcamp in Settings is `bag`; the web uses Bandcamp's own mark.
5. Raw sizes still in the type baseline: `WatchViews.swift` (13), `PlaylistImportView.swift` (7),
   `SearchHome.swift` (6), `SearchResults.swift` (11), `LibraryHealthSettings.swift` (7) (#165 is taking these).

## Grades

Rubric 1–10: Verbosity, Hierarchy, Visual polish, Controls, States, Consistency, Speed (7 = polished indie app,
9 = Apple). Before → after; one number when it didn't move.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall |
|---|---|---|---|---|---|---|---|---|
| Search home | 8.5 | 8 | 8→8.5 | 8 | 8.5 | 7→8.5 | 8.5 | 8.1→8.4 |
| Search results | 8.5 | 8 | 8→8.5 | 7.5→8 | 8.5 | 7→8.5 | 8.5 | 8→8.4 |
| Release | 8.5 | 8.5 | 8.5 | 8.5 | 8.5 | 7.5→8.5 | 8.5 | 8.4→8.5 |
| Album | 8.5 | 7.5→8.5 | 7.5→8.5 | 7.5→8.5 | 8 | 6.5→8.5 | 8.5 | 7.8→8.5 |
| Song | 8.5 | 8 | 8 | 8 | 8 | 7.5→8 | 8.5 | 8.1→8.2 |
| Artist | 8.5 | 8 | 7.5→8.5 | 8 | 8.5 | 6.5→8.5 | 8.5 | 7.9→8.4 |
| New releases | 8.5 | 8 | 8→8.5 | 8 | 7.5→8.5 | 7→8.5 | 8.5 | 7.9→8.4 |
| Shelf | 8.5 | 7→8.5 | 8→8.5 | 8 | 8 | 6.5→8.5 | 8.5 | 7.8→8.4 |
| Your library (stats) | 8 | 8 | 8 | 8 | 8.5 | 7.5→8.5 | 8.5 | 8.1→8.2 |
| Downloads | 8 | 8.5 | 8→8.5 | 8 | 8.5 | 7.5→8.5 | 8.5 | 8.1→8.4 |
| Review | 8 | 8.5 | 8→8.5 | 8→8.5 | 7.5→8.5 | 7→8.5 | 8.5 | 7.9→8.4 |
| History | 8.5 | 8.5 | 8→8.5 | 8 | 8.5 | 7→8.5 | 8.5 | 8.1→8.4 |
| Wishlist | 8 | 8 | 8 | 8→8.5 | 8.5 | 7.5→8.5 | 8.5 | 8.1→8.3 |
| Add music | 8.5 | 8.5 | 8.5 | 8.5 | 8.5 | 8→8.5 | 8.5 | 8.4→8.5 |
| Playlists | 8.5 | 8.5 | 8.5 | 8.5 | 8.5 | 8→8.5 | 8.5 | 8.4→8.5 |
| Diary | 8.5 | 8 | 8 | 8 | 8.5 | 7→8.5 | 8.5 | 8→8.3 |
| Settings and sections | 8 | 8.5 | 8 | 8.5 | 7.5→8.5 | 7→8.5 | 8.5 | 8→8.4 |
| Soulseek (people) | 8 | 8 | 7.5→8.5 | 8 | 8 | 6.5→8.5 | 8.5 | 7.8→8.3 |
| Person | 8.5 | 8.5 | 7.5→8.5 | 8.5 | 8.5 | 7→8.5 | 8.5 | 8.1→8.5 |
| Messages, conversation | 8.5 | 8 | 7.5→8 | 8 | 6→8.5 | 6.5→8.5 | 8.5 | 7.6→8.3 |
| Rooms, room | 8.5 | 8 | 7.5→8 | 8 | 6→8.5 | 6.5→8.5 | 8.5 | 7.6→8.3 |
| Uploads | 8 | 8 | 8→8.5 | 8 | 8 | 6.5→8.5 | 8.5 | 7.9→8.2 |
| Inbox | 8.5 | 8.5 | 8 | 8.5 | 8.5 | 7.5→8.5 | 8.5 | 8.3→8.4 |
| Avatar menu | 8.5 | 8.5 | 8 | 8.5 | 8.5 | 8→8.5 | 8.5 | 8.4→8.5 |
| Sign in, setup | 8.5 | 8.5 | 8.5 | 8.5 | 8 | 8 | 8.5 | 8.4 |

Consistency across the web app: 7.1 → 8.5. Overall: 8.0 → 8.4. (Downloads' row covers and the album's
Get best copy came after #164.)

## Shots

Before and after, phone and desktop, night and blue hour, on `pr-assets/ui/round-11-web` (linked from the PR).
