# Round 7, colour and contrast: Search, Release, Album, Artist, Review, Inbox (2026-12-21)

Pillar 3 rules: all text 4.5:1 and glyphs 3:1 in light and dark, solid inks (no opacity text), one
accent for the primary action and the current selection, status never by colour alone, hi-res gold only
for quality, red only for errors. This round also built the shared tokens
([colour-tokens.md](colour-tokens.md)) and swapped the whole app onto them. Graded from code first, then
web Playwright shots (phone 390×844 and desktop 1440, blue hour and night, mocked API, 150 ms) and the
iOS simulator shots from CI.

Columns, 1–10: **Contr.** contrast of the weakest text that carries meaning; **Accent** how strictly the
purple means "act here" or "selected"; **States** whether ready, downloading, warning, failed and quality
look the same as on every other screen; **Overall** the full rubric (Verbosity, Hierarchy, Visual polish,
Controls, States, Consistency, Speed). Overall mean over these 12 screens **7.54 → 7.92**.

| Screen | Contr. | Accent | States | Overall | What changed |
|---|---|---|---|---|---|
| Web search results | 5→9 | 4→8 | 5→8 | 7→8 | years, counts and column heads were `/60`–`/70` (2.4–3.9:1), now tertiary ink; the sharer's initial on each copy was a per-person rainbow hue, now one neutral monogram (Messages); "Another copy" and the downloading percentage were purple, now neutral; a partial copy is warning orange, not hi-res gold; the link glyph in the search field is neutral |
| Web release modal | 5→9 | 5→8 | 6→8 | 8→8 | an unticked track faded to 45% (about 2:1), now tertiary ink; the artist is a neutral link (Nautiline); following icons in ⋯ are plain glyphs; progress is an ink bar and a grey spinner; "Missing" and "3 of 12 in library" are warning orange |
| Web Album | 7→9 | 6→9 | 8→8 | 7.5→8 | the artist line is neutral, with a hover underline; track numbers solid |
| Web Artist | 8→9 | 8→8 | 6→8 | 7→7.5 | an owned album's title was green; now the title is ink and the tick carries it (Apple Music) |
| Web Review | 6→9 | 8→8 | 5→8 | 8→8 | warnings and suspect transcodes were hi-res gold next to the FLAC label, now orange; a skipped track faded to 55%, now tertiary ink; track numbers solid |
| Web notifications | 8→9 | 8→8 | 8→8 | 7→7 | no layout change; unread dots keep the accent (Mail), icons neutral, failures red |
| iOS Release sheet | 5→9 | 5→8 | 6→8 | 8→8.5 | tertiary ink is solid (was 0.6 opacity); artist link neutral; the progress ring is ink, then a green tick when done; "Missing" orange; "+3 tracks" green |
| iOS Album | 5→9 | 6→9 | 7→8 | 8→8.5 | the artist link is neutral (Nautiline); tertiary ink solid; missing-cover disc on the ornament token |
| iOS Artist | 5→9 | 8→8 | 6→6 | 7→7.5 | tertiary ink only; green titles stay until #133 lands (it edits `ArtistView.swift`) |
| iOS Review detail | 5→9 | 8→8 | 5→8 | 8→8 | "to look at", warnings and suspect transcodes are orange, apart from the FLAC label |
| iOS Search results | 5→9 | 4→8 | 5→8 | 8→8.5 | the sharer marks were rainbow hues, now one neutral monogram; artist and "See all" neutral; the downloading percentage and Search home's "Downloading" are secondary ink; no purple wash under a downloading cover's ring; a partial cover is orange |
| iOS Inbox | 5→9 | 5→8 | 6→8 | 7→8 | icons are secondary ink unless they mean something (red failed, green ready, orange "pick a copy"); the half-height sheet sits on a smoked surface so Explore's bright covers don't show through the rows (HIG Materials) |

Patterns, and where they come from: neutral artist links under a title (Nautiline, Helmarr); a tick on
the cover rather than coloured titles for what you own (Apple Music); one neutral monogram for people
without pictures (Messages); grey progress, with colour only once it's done or failed (Helmarr's job
rows); one accent, the rest from artwork (Apple Music, Spotify).

## Decisions taken

- Secondary ink in blue hour is darker (`#4b5073`, 6.55:1) and the old secondary (`#5c6184`) becomes
  tertiary, so the three steps stay apart and all pass 4.5:1 on the wash too.
- `q-unknown` is the tertiary ink (4.65:1 or more), since "unknown" is a lack of information, not a tier.
- A new `warning` token (orange) for "needs you, partial, missing, suspect"; iOS `statusWait` points at
  it. Hi-res gold means quality only.
- Unread dots keep the accent (Mail, Messages). Text buttons that are the action in their row (Undo,
  Try again, Review) keep the tint; "See all", artist links, progress and status are neutral.
- Decorative glyphs (a missing cover's disc, empty-state art) get a solid `ornament` token instead of
  an opacity, and are exempt from contrast like any decoration.
- Third-party brand colours (Bandcamp, SoundCloud, Last.fm, ListenBrainz, the star) are tokens, darkened
  in blue hour to reach 3:1 for glyphs and 4.5:1 for text.
- Count badges inside filter chips take the chip's ink, not a faded copy of it.
- The check is a `bun test` like round 6's: token contrast from `index.css`, plus a scan for opacity text
  and raw colours, with a shrinking baseline. iOS gets the same contrast test in `AppearanceTests`.

## Left for later (files open PRs touch)

Web: `search-page.tsx` (the search subtitle `/85`; #127), `settings-page.tsx` (#125, #106),
`profile-menu.tsx` (Profile is another session's; its "wait" dot is still gold). iOS: `ArtistView.swift`, `LibraryHealthSettings.swift`, `SplitAlbumsView.swift`, `LibraryCheck.swift`
(#133), `PlaylistImportView.swift`, `AdminSettings.swift` (#127, #125), and `Diary/Stars.swift` (faded
stars, area C). #130's files (Downloads, hunts, Requests, `LibraryKit`) merged during this round and are
swapped here, as are #136's (Search home, Inbox, Album, the best-copy button, cover states), on top of
what #136 added. Counts are in `web/test/colour-tokens.test.ts`.

## Worst left

1. iOS Artist keeps green titles until #133 lands (`ArtistView.swift`): drop them, the tick on the cover
   says it.
2. Field and input borders at night are 9–14% white, under 3:1 for a control's edge. Areas B and C, or
   round 8, should give fields a solid `input` border.
3. Release and Review could tint from the artwork (Plexamp UltraBlur, Apple Music), contrast-checked
   first. Not done here.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/search-copies-dark-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/search-copies-dark-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/search-copies-light-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/search-copies-light-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/release-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/release-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/release-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/release-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/album-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/album-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/album-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/album-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/artist-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/artist-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/artist-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/artist-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/review-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/review-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/review-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/review-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/release-dark-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/release-dark-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/release-light-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/release-light-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-release-sheet-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-release-sheet-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-release-sheet-light-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-release-sheet-light-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-search-results-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-search-results-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-search-results-light-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-search-results-light-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-inbox-light-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-inbox-light-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-review-detail-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-review-detail-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-album-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-a/ios-album-after.jpg?raw=true) |

Every shot, light and dark, phone 390 and desktop 1440: [pr-assets/ui/round-7-colour-a](https://github.com/PndaMan/delune/tree/pr-assets/ui/round-7-colour-a).

## Leftovers (2026-12-22)

Worst left 1 and 2 above, and the baseline files no open PR holds now (#133, #127 merged).

| Screen | Contr. | Accent | States | Overall | What changed |
|---|---|---|---|---|---|
| Web fields (search field, Settings, Connections, Bandcamp, Sharing, Requests, chat) | 4→9 | 8→8 | 6→8 | 7→8 | a field's edge was 1.2–1.5:1 (`#c9cee2`, 14% white at night), now a solid `input` at 3.1–3.9:1 on every surface; every `input`, `textarea` and `select` takes it from the base layer; a switch when off is the same 3:1 |
| Web link page | 8→9 | 8→8 | 8→8 | 8→8 | the facts line under a pasted link was `foreground/85`, now solid ink |
| iOS Artist | 8→9 | 6→8 | 7→8 | 7→7.5 | an owned album's title and year were green; now ink and secondary ink, the tick on the cover says it (Apple Music); "Getting 3" is ink, not "ready" green |
| iOS fields (Library filter, Soulseek search, Admin) | 4→9 | 8→8 | 7→7 | 7→7.5 | `fieldBorder` was 16% and 14% ink (1.4:1), now solid and 3:1 on ground, surface and wash |
| iOS Library health | 6→9 | 7→8 | 8→8 | 7→7.5 | a removed copy's circle was `inkSecondary` at 50%, now tertiary ink; the ListenBrainz chip uses its token |

`AppearanceTests.textIsReadableEverywhere` and `colour-tokens.test.ts` hold the 3:1 edge in every
theme. Baseline left: `Diary/Stars.swift` and `settings-page.tsx`, both in #138 (area C).

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-leftovers/settings-light-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-leftovers/settings-light-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-leftovers/settings-dark-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-leftovers/settings-dark-desktop-after.jpg?raw=true) |

Every shot, light and dark: [pr-assets/ui/round-7-colour-leftovers](https://github.com/PndaMan/delune/tree/pr-assets/ui/round-7-colour-leftovers).
