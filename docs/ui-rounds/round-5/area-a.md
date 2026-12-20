# Round 5, hierarchy and layout: Search, Release, Album, Artist, Review, Inbox (2026-12-20)

Pillar 1 rules: one focal point per screen, at most one filled (or `.glassProminent`) action,
glass only on floating controls, flat rows instead of boxed lists, one leading edge, and Apple
Music's order on release and artist screens (cover, title, one facts line, the action, then the
tracks). Graded from code first (every state: loading, empty, failed, owned, downloading,
request-only), then web Playwright shots (phone 390×844, desktop 1440, mocked API, 150 ms) and the
CI `ios-screenshots`. Mean over these 12 screens **7.33 → 7.5**.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Web release modal | 8 | 8→9 | 7→8 | 8 | 7 | 8 | 6 | 7→8 | Download and ⋯ sit under the facts, above the tracks, on phones and desktop (was pinned at the bottom of the phone sheet and the foot of the desktop column); a download in flight and a sent request are flat lines, not boxed cards |
| Web search results | 7 | 6→7 | 6 | 7 | 7 | 6→7 | 6 | 7 | the kind toggle selects in ink, not brand fill, so Get best copy is the one filled button; with it on screen, Add to wishlist and See the artist's albums are outlined; songs are flat rows, not a boxed list |
| Web Artist | 7 | 7→8 | 6→7 | 7 | 7 | 6→7 | 6 | 7 | big round picture first, the name under it, then Follow; no title above a small picture; album tiles lose their padded hover box so covers share the headings' edge |
| Web Album sheet | 8 | 8 | 7 | 8 | 7 | 7 | 6 | 7 | already in Apple Music's order; not changed |
| Web Review | 8 | 7→8 | 7 | 8 | 7 | 8 | 6 | 7→8 | only the first release's Approve or Import is filled; the rest are outlined, so two waiting albums no longer show two equal purple buttons |
| Web notifications | 7 | 6→7 | 6 | 7 | 7 | 6→7 | 7 | 7 | as on the iPhone: what happened in bold, the time on its right, one detail line; icons grey except problems; Get is outlined |
| iOS Release sheet | 8 | 8→9 | 7 | 8 | 7 | 8 | 7 | 8 | Download (or the request, or the download's progress) under the facts, above the tracks, instead of pinned on glass at the bottom; progress is a flat row, no glass on content |
| iOS Album | 8 | 8→9 | 8 | 8 | 7 | 8 | 6 | 8 | Get best copy under the facts, above the tracks; an album you have shows Find on Soulseek as plain glass, not a filled button |
| iOS Artist | 8 | 8 | 7 | 8 | 7 | 8 | 6 | 7 | concerts follow the albums instead of sitting between Download missing and the discography |
| iOS Review detail | 8 | 8 | 7 | 8 | 7 | 7→8 | 7 | 8 | the cover sits on the title's leading edge, not centred over left-aligned text |
| iOS Search results | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 8 | not changed: #114 owns `SearchResults.swift` |
| iOS Inbox | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | not changed: a free FLAC's filled Get lives in `HuntViews.swift` (Downloads, #114) |

## `.glassProminent` audit (area A)

| Where | Screen | Verdict |
|---|---|---|
| `BestCopyButton.swift` | Album, Song, Search hero | the one primary; `prominent: false` where another is on screen |
| `ArtistView.swift` | Artist | Download missing albums, the one primary |
| `ReleaseView.swift` via `StickyActionButton` | Release | Download or Request, the one primary |
| `AlbumView.swift` via `StickyActionButton` | Album, can't hunt | Find on Soulseek, now plain glass when the album is owned |
| `ReviewView.swift` | Review detail | Import or Approve, pinned: the decision comes after reading the tracks |
| `ReviewPlayer.swift` | Ready to check | Import all clean, the one primary on the list |
| `SearchResults.swift` | Search, nothing found | already plain when Get best copy shows (round 4) |

## Decisions taken

- The release and album screens follow Apple Music's order on both platforms, so Download moves
  above the tracks and is no longer pinned to the bottom. Review keeps its pinned Approve: there the
  tracks are what you decide on.
- Web Review fills only the first card's button; the list's first row is the focal point.
- The phone release sheet keeps its centred cover and title, as Apple Music does.
- Web inbox icons stay Lucide glyphs (the web has no per-notification cover), but grey.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-a/release-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-a/release-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-a/release-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-a/release-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-a/artist-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-a/artist-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-a/review-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-a/review-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-a/inbox-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-5-hierarchy-a/inbox-desktop-after.jpg?raw=true) |

## Worst left

iOS Inbox's filled Get on free FLAC rows (Downloads area); the web search page still has two rows
of chips (kind, then quality); web Artist has no Download missing albums, unlike the iPhone.
