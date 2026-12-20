# Type scale (round 6, 2026-12-20)

One scale on both platforms. iOS: `TypeRole` in `ios/Delune/UI/Theme/Typography.swift`. Web: the `type-*`
utilities in `web/src/index.css`. All type is IBM Plex Sans (OFL); SF Symbols on iOS use the same roles.

| Role | iOS | Web | Weight | Use |
|---|---|---|---|---|
| hero | `.hero` 52 | `type-hero` 52, 64 from `sm` | bold / 600 | big figures: the library's album count |
| display | `.display` 34 | `type-display` 34, 44 from `sm` | bold / 600 | page titles: Search, Artist, a link's title |
| title | `.title` 28 | `type-title` 28 | semibold (bold on sheets) | sheet titles: Release, Album, Song, Review detail |
| section | `.section` 22 | `type-section` 22 | semibold | section headings ("Copies on Soulseek", "In your library") |
| headline | `.headline` 18 | `type-headline` 18 | semibold; regular for the artist under a title | the artist line, prominent row titles |
| rowTitle | `.rowTitle` 16 | `type-row-title` 16 | medium | list rows that lead a screen |
| body | `.body` 15 (`.bodyMedium` for buttons) | `type-body` 15 | regular | body text, buttons, iOS track rows and facts lines |
| detail | `.detail` 14 | `type-detail` 14 | regular | web track rows and facts lines, row details |
| footnote | `.footnote` 13 | `type-footnote` 13 | regular | metadata: track numbers, times, sizes, who shares it |
| caption | `.caption` 12 | `type-caption` 12 | medium | count badges only |

Rules:
- A title, then the facts line, then metadata, each a step down. The facts line takes the row size in the
  secondary colour; metadata is one step below it.
- Weight is set with the role (`.plex(.body, weight: .semibold)`, `type-body font-semibold`). A `font-*`,
  `tracking-*` or `leading-*` class still wins over a heading role's default.
- iOS icons: `.font(.glyph(role, weight:))`, which scales with Dynamic Type. Codes and keys: `.mono(role)`.
- Type drawn to fit a fixed shape (initials in an avatar, a badge on a cover) may keep a computed size,
  marked `// type-scale: fixed`.
- Numbers: Plex's figures are tabular, the web sets `tabular-nums` on `html`, and iOS rows add
  `.monospacedDigit()`.
- `web/test/type-scale.test.ts` (in `bun test`) fails on new `text-[13.5px]`, `text-sm`, `.plex(size:)` or
  `.system(size:)`. Its baseline lists files that open PRs were editing; counts there may only go down.

Mapping used for the swap: ≤12 → caption, 12.5–13 → footnote, 13.5–14.5 → detail, 15 → body,
15.5–16.5 → rowTitle, 17–19 → headline, 20–24 → section, 26–32 → title, 34–48 → display, 52+ → hero.
