# Round 6, typography: Search, Release, Album, Artist, Review, Inbox (2026-12-20)

Pillar 2 rules: one named scale per platform, at most three sizes under the page title, body 15 or
more, nothing under 12 px or 11 pt, no light text weights, every iOS font and icon scaling with
Dynamic Type, tabular figures, one-line row titles. This round also built the shared scale
([type-scale.md](type-scale.md)) and swapped the whole app onto it. Graded from code first, then web
Playwright shots (phone 390×844, desktop 1440, mocked API, 150 ms). "Sizes" counts the text sizes under
the title, buttons aside. Overall mean over these 12 screens **7.5 → 7.58**.

| Screen | Sizes | Type | Hier. | Consist. | Overall | What changed |
|---|---|---|---|---|---|---|
| Web release modal | 6 → 3 | 5→8 | 9 | 8 | 8 | artist 18, facts and tracks 14, metadata 13; "Missing" is metadata, not a 12 px tag; the title is 28 at every width, not a viewport clamp |
| Web search results | 9 → 5 | 4→6 | 7 | 7→8 | 7 | Songs, Copies on Soulseek and Radiohead's albums are 22 px headings, as on Artist; a song hit has two lines, not three (who shares it is on hover) |
| Web Artist | 4 → 3 | 6→8 | 8 | 7→8 | 7 | the name is the display size every page title uses (34, 44 on desktop), not its own 40/52 |
| Web Album sheet | 5 → 3 | 5→8 | 8→9 | 7→8 | 7→8 | title 28 on phones too (was 22), the artist regular as on Release, tracks 14 like Release's; the song sheet's words are 18, as on iOS |
| Web Review | 7 → 4 | 5→7 | 8 | 8 | 8 | "Recently imported" is a section heading, not grey 14 px text; player times 13, not 12 |
| Web notifications | 4 → 3 | 6→8 | 7 | 7 | 7 | the time is metadata size (13), no 12 px |
| iOS Release sheet | 5 → 3 | 6→8 | 9 | 8 | 8 | the facts line is 15 in the secondary colour, the size of the tracks; "Missing" 13, not 11.5 |
| iOS Album | 5 → 3 | 6→8 | 9 | 8→9 | 8 | facts 15 as on Release; Find on Soulseek is a 15 medium button like Song's, not 18 |
| iOS Artist | 5 → 4 | 6→7 | 8 | 8 | 7 | name and headings on the scale; no layout change |
| iOS Review detail | 4 → 3 | 6→8 | 8 | 8 | 8 | track rows 15 like every other tracklist (were 16); problems 15 |
| iOS Search results | 6 | 5 | 8 | 8 | 8 | not changed: #114 owns `SearchResults.swift` and `SearchHome.swift` |
| iOS Inbox | 4 → 3 | 6→8 | 7→8 | 7 | 7 | the note under each item is 13 like the web's, under a 15 title |

Every iOS icon on these screens now uses `.glyph(role)`, so it scales with Dynamic Type. The exceptions
are the badge on an Inbox cover and initials in avatars, which are sized to fit their shape.

## Decisions taken

- Web roles carry the size, plus weight and tracking for headings. A `font-*` class on the same element
  still wins, so the mechanical swap kept each element's weight.
- iOS footnote is 13, not 12.5, on both platforms: no half points.
- A 10th role, `hero` (52, or 64 on desktop web), keeps the album-count figures big instead of folding
  them into display.
- Sheets (Release, Album, Song, Review detail) use title 28; full pages (Search, Artist, Review, a
  link) use display. The artist line under a title is headline 18, regular weight.
- The facts line uses the row size in the secondary colour, so the order reads title, then facts, then
  metadata. Track rows are 15 on iOS (Apple Music) and 14 on the denser web layout.
- The check is a `bun test` that scans web and iOS sources, because it runs in CI already. Files that open
  PRs were editing keep their raw sizes in a baseline that may only shrink.

## Left for later (files that open PRs touch)

Web: `settings-page.tsx`, `diary-page.tsx`, `downloads-page.tsx`, `radar-page.tsx`, `hunts-section.tsx`,
`library-health-panel.tsx`, `library-tags-panel.tsx`, `playlist-import.tsx`, `requests-section.tsx`,
`storage-panel.tsx`, `watch-rows.tsx`. iOS: `SearchHome`, `SearchResults`, `PlaylistImportView`,
`DownloadsView`, `HuntViews`, `WishlistView`, `ExploreView`, `ShelfViews`, `WatchViews`, `DiaryView`,
`DiaryConflictsView`, `SettingsView`, `SettingsKit`, `LibraryCheck`, `LibraryHealthSettings`.
The counts are in `web/test/type-scale.test.ts`.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-a/release-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-a/release-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-a/album-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-a/album-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-a/artist-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-a/artist-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-a/search-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-a/search-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-a/review-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-6-type-a/review-phone-after.jpg?raw=true) |

## Worst left

iOS Search results and Search home still use eleven raw sizes (#114). The web search page still has five
sizes under its title, because the results mix albums, songs and copies.
