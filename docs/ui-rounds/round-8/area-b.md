# Round 8, spacing and rhythm: Downloads, Wishlist, History, Requests, Playlists, Playlist import, Add music, Sign in, Pairing, Best copies (2026-12-22)

Rules and tokens from round 8 A ([spacing-scale.md](spacing-scale.md)): a 20 page margin, 40 between
sections, 24 between groups, title to detail 2–4, 44 tap targets, 64 after the last row. Graded from code
first (loading, empty, error, partial and floating-bar states), then web Playwright shots (phone 390×844
and desktop 1440, mocked API, 150 ms) and the iOS simulator shots from CI. Tap areas measured with the
round's touch audit (phone, coarse pointer): every area B screen has 0 targets under 44 px after this
round (Pair a phone had 1, its address field at 40 px).

Columns, 1–10: **Rhythm** one leading edge, margins, section and group gaps, one row height per list,
density against Apple Music and Nautiline; **Overall** the full rubric (Verbosity, Hierarchy, Visual
polish, Controls, States, Consistency, Speed). Rhythm mean over these 20 screens **6.6 → 8.0**; overall
**7.8 → 8.1**.

| Screen | Rhythm | Overall | What changed |
|---|---|---|---|
| Web Downloads | 7→8 | 7.5→7.5 | title to the first section is the 24 group gap, sections 40 apart on the tokens (`mt-group`, `mt-section`); rows unchanged until #142 lands (see Left for later) |
| Web Requests | 7→8 | 7.5→7.5 | 40 above it, as every Downloads section |
| Web Best copies | 6→6 | 7.5→7.5 | not touched: `hunts-section.tsx` and `best-copy.tsx` belong to open PRs #142 and #152 |
| Web Wishlist | 7→8 | 7.5→8 | groups 24 apart (was 20); album rows 12 art to text like every other list (was 16) |
| Web History | 6→8 | 7.5→8 | the filter row sits on its list: 12 to the first row (was 28); rows 72 (56 art, 8 above and below, was 80) and 12 art to text; 96 of dead space after the list is now the 64 page end |
| Web Playlists | 4→8 | 7.5→8 | the rows were inset 8 from the title (art at 28, title at 20), now one leading edge; 64 mosaics shrink to the 56 every other album list uses, 12 to the text, 72 rows |
| Web Playlist | 7→8 | 8→8 | back link, cover and track list 24 apart (were 20 and 32); cover to title 24; ⋯ is 44 |
| Web Missing | 7→8 | 8→8 | sections 40 apart (were 32); nested songs line up with the album title (68, was 72); art to text 12 |
| Web Playlist import | 4→8 | 7.5→8 | the album list touched the "Spotify playlist" line (0 gap), now 24 below it; 64 art to 56, 12 to the text; the floating Get button gets 120 of clearance so the last row and the unmatched songs scroll clear of it |
| Web Add music | 7→8 | 8→8 | the drop zone, the album fields and Add sit 24 apart (were 20, 16, 20) |
| Web Pair a phone | 6→8 | 7.5→8 | the sheet margin was 24, now 20 like every sheet; QR, code and address field 24/16/24; the address field is 44 (was 40) |
| Web Sign in | 7→8 | 8→8 | the 20 margin is the token |
| iOS Downloads | 7→8 | 8→8 | request, best-copy, download and add-music rows 72 (8 above and below 56 art, was 80), as on Wishlist and History; 64 after the last row (was 32) |
| iOS Requests | 7→8 | 8→8 | the same 72 rows |
| iOS Best copies | 7→8 | 8→8 | hunt rows 72 |
| iOS Wishlist | 5→8 | 7.5→8 | an empty navigation bar left about 44 pt of dead space between the grabber and the title; the bar is gone and the title sits 20 under the grabber |
| iOS History | 5→8 | 7.5→8 | the same as Wishlist |
| iOS Playlists, Missing | 7→8 | 8→8 | 72 rows, 64 after the last row |
| iOS Playlist import | 6→8 | 7.5→8 | title to facts 4 (was 8), facts to the list 24 (was 20); 64 art to the 56 row size and 12 to the text (was 16), rows 72 (were 88); 64 after the list |
| iOS Pairing, Sign in | 7→8 | 8→8 | Pairing: title to the line under it 4, then 24 to the scanner and 24 to the address field (were 8, 16, 16); the paste button answers a 44 pt tap. Sign in: a label sits 8 above its field, 24 between fields (was 12 and 20, so labels floated between fields) |

Patterns: Apple Music library rows (56 art, 72 pt row, 12 art to text); Nautiline's single leading
edge for art and titles; sheets that start with their title under the grabber (Apple Music's queue, Find
My); a filter row directly on top of the list it filters (Apple Music Library).

## Decisions taken

- Rows with 56 pt art pad 8 above and below (72 pt rows, Apple Music) on both platforms; text-only rows
  keep `py-row` 12. The shared `FlatRow` and `SectionHeader` are unchanged.
- Web Downloads keeps its 80 px rows this round: `hunts-section.tsx` (#142) can't change, and one page
  with two row heights is worse than one page a step looser. iOS Downloads moves to 72 because every
  row there is in area B files.
- Sheets with no controls in their bar (iOS Wishlist, History) hide the bar instead of keeping an empty
  one.
- A floating action over a list leaves `pb-30` (120, `Spacing.clearance`) after the list.
- #150 merged mid-round; its files are library and settings screens, not area B, so they are left to
  area C. Its new `CheckLoad.swift` broke the spacing check on main (`.padding(.vertical, 40)`); it is
  `Spacing.section` here so CI is green.

## Left for later

- Web Best copies and the Downloads row density wait for #142 (`hunts-section.tsx`) and #152
  (`best-copy.tsx`). When they merge: run the round 8 A swap on both, then move `JobCard`,
  `RequestsSection` and hunt rows to `gap-inline py-2` together.
- iOS Downloads: the page title sits about 45 pt above "Ready to check", because the plain list adds its
  own header inset on top of `SectionHeader`'s 24. Fixing it means changing the shared `SectionHeader`.
- iOS Ready to check rows (`ReviewView.swift`, area A) keep their large covers.
