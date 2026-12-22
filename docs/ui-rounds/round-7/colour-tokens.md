# Colour tokens (round 7, 2026-12-21)

One set of colours on both platforms. Web: the custom properties in `web/src/index.css` (Tailwind
`text-*`, `bg-*`, `border-*` utilities). iOS: `Palette` in `ios/Delune/UI/Theme/Palette.swift`
(`.foregroundStyle(.inkSecondary)`). Contrast is WCAG 2 (APCA is not licensed for us). Each ratio is
against the page ground, then in brackets the lowest over ground, card, popover and wash
(`muted`/`secondary` on web, `wash` on iOS). Blue hour is the light theme, night the dark one.

## Text and state

| Web | iOS | Blue hour | Ratio | Night | Ratio |
|---|---|---|---|---|---|
| `foreground` | `ink` | `#1a1d38` | 13.83 (12.75) | `#edebe1` | 15.48 (12.28) |
| `muted-foreground` | `inkSecondary` | `#4b5073` | 6.55 (6.04) | `#959ac0` | 6.75 (5.36) |
| `tertiary-foreground` | `inkTertiary` | `#5c6184` | 5.05 (4.65) | `#8a8fb5` | 5.88 (4.67) |
| `primary` | `brand` | `#5646d0` | 5.55 (5.11) | `#ab9dff` | 7.93 (6.29) |
| `destructive` | `danger` | `#b3303f` | 5.18 (4.77) | `#ff8a8a` | 8.15 (6.47) |
| `warning` | `warning` | `#9a4700` | 5.39 (4.97) | `#ffa463` | 9.47 (7.51) |
| `q-hires` | `qualityHiRes` | `#825805` | 5.27 (4.86) | `#f2cf7e` | 12.34 (9.79) |
| `q-lossless` | `qualityLossless` | `#15705a` | 5.05 (4.65) | `#8fdcc6` | 11.65 (9.24) |
| `q-lossy` | `qualityLossy` | `#56608c` | 5.12 (4.72) | `#8c95c2` | 6.34 (5.03) |
| `q-unknown` | `qualityUnknown` | `#5c6184` | 5.05 (4.65) | `#8a8fb5` | 5.88 (4.67) |

Midnight keeps night's inks (lowest: secondary 6.44, tertiary 5.61). Forest has its own: ink `#e8ede1`,
secondary `#95b2a0`, tertiary and unknown `#83a08e` (lowest 11.94, 6.20, 5.00). Text on the accent:
`primary-foreground` 6.21 in blue hour, 7.93 at night.

Before this round, `muted-foreground/70` was 2.85 (blue hour) and 3.90 (night), `/60` and iOS
`inkTertiary` (0.6 opacity) 2.39 and 3.20, and `--q-unknown` 2.67 and 2.81.

## Glyphs, marks and decoration (3:1 for glyphs)

| Web | iOS | Blue hour | Ratio | Night | Ratio | Use |
|---|---|---|---|---|---|---|
| `star` | `.star` | `#a16207` | 4.14 (3.82) | `#facc15` | 12.08 (9.59) | favourites and ratings |
| `brand-bandcamp` | – | `#1a7f9b` | 3.88 (3.57) | `#1da0c3` | 6.05 (4.80) | Bandcamp's glyph |
| `brand-soundcloud` | – | `#ad3a0a` | 5.21 (4.81) | `#ff7a33` | 7.12 (5.65) | SoundCloud's glyph and "Following" |
| `brand-lastfm` | `.lastfm` | `#d51007` | white 5.38 | same | | the Last.fm chip behind white initials |
| `brand-listenbrainz` | `.listenBrainz` | `#bf5520` | white 4.63 | same | | the ListenBrainz chip |
| `input` | `fieldBorder` | `#767b98` | 3.49 (3.22) | `#6c7192` | 3.89 (3.09) | a field's edge (inputs, selects, the search field, a switch when off); midnight 3.71, forest `#627c6d` 3.13 |
| `ornament` | `ornament` | `#abaec5` | decoration | `#4d5173` | decoration | the disc on a missing cover, empty-state art; never text or a control |
| `scrim` | `.scrim` | `rgb(5 6 15 / 0.7)` | | same | | behind dialogs and sheets |
| – | `swipeNeutral` | `#5c6184` | white 5.98 | `#4d5173` | white 7.68 | a quiet swipe action (Pause, Try someone else), never the wash |

## Rules

- Text is a solid token, never an opacity of one: no `text-muted-foreground/60`, no
  `.ink.opacity(0.85)`. Three steps: `foreground` for titles and body, `muted-foreground` for the
  facts line and artists, `tertiary-foreground` for track numbers, years, counts and placeholders.
- The accent (`primary`, iOS `brand`) is for the one primary action, the current selection (checked
  tracks, the playing row, an active filter) and unread dots. Artist links, "See all", progress,
  status words and avatars are neutral ink. Text buttons that are the action in their row (Undo,
  Try again, Review) keep the tint, as iOS does.
- State colours, the same on every screen, always with a word or glyph:

  | State | Web | iOS | With |
  |---|---|---|---|
  | ready, in library, imported | `q-lossless` | `statusGood` | a tick or the word |
  | downloading, queued, waiting | `muted-foreground` | `statusBusy` | a spinner, ring or percentage |
  | needs you, partial, missing, suspect, declined | `warning` | `warning` (`statusWait`) | a triangle, hand or the word |
  | failed, damaged, destructive | `destructive` | `danger` (`statusBad`) | an alert glyph or the word |
  | quality | `q-hires`, `q-lossless`, `q-lossy`, `q-unknown` | `quality*` | the label ("FLAC 24/96") |

  Hi-res gold is only ever quality. A warning is orange, so "1 track to look at" no longer looks like
  a hi-res badge.
- Brand colours of other services live in tokens, not in components.
- Disabled controls may still fade (`disabled:opacity-*`); WCAG exempts inactive controls.

## The check

`web/test/colour-tokens.test.ts` runs in `bun test`:

1. It reads `index.css` and fails if any text or state token is not a solid `#rrggbb`, or is under 4.5:1
   on any surface in blue hour, night, midnight or forest. `ios/DeluneTests/AppearanceTests.swift`
   does the same for `Palette`.
2. It fails on new opacity text (`text-*/NN` on web, `foregroundStyle(… .opacity(…))` on iOS) and new
   raw colours (hex, `rgb()`/`oklch()`, Tailwind's own palette like `text-yellow-400`, `Color(hex:)`,
   `Color(hue:)`, `.orange`). A line may opt out with a `// colour: <reason>` comment when the colour is
   data (a theme swatch) or not text (a skeleton).
3. A field's edge (`--input`, iOS `fieldBorder`) is solid and 3:1 or more on every surface in every theme
   (WCAG 1.4.11). Fields take it from the base layer; outline buttons keep the hairline.
4. Its baseline lists files that open PRs were editing, with the count they still have. Counts may only
   go down; delete a line at zero.
