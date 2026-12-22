# Spacing scale (round 8, 2026-12-22)

One 4 pt scale on both platforms. Web: Tailwind's whole steps (1 = 4 px) plus the named roles in
`web/src/index.css` (`@theme static`). iOS: `Spacing` in `ios/Delune/UI/Theme/Metrics.swift`. A number
on web is the same number of points on iOS.

## The steps

| pt | Web | iOS | Use |
|---|---|---|---|
| 2 | `0.5`, `hair` | `Spacing.hair` | title to detail inside one row or block, never between rows |
| 4 | `1` | `Spacing.xxs` | tight pairs: a glyph and its count, a status line under a title |
| 8 | `2` | `Spacing.xs` | an icon and its label, chips in a row |
| 12 | `3`, `row`, `inline` | `Spacing.s`, `rowPadding`, `inline` | art to text, a row's top and bottom padding, a section header to its content |
| 16 | `4` | `Spacing.m` | shelf tiles, a big cover to its text |
| 20 | `5`, `page` | `Spacing.l`, `page` | page margin, left and right |
| 24 | `6`, `group` | `Spacing.xl`, `group` | between groups inside a section: a cover to its title, a title block to its one action, filters to their list |
| 32 | `8` | `Spacing.xxl` | |
| 40 | `10`, `section` | `Spacing.section` | between page sections |
| 44 | `11`, `hit` | `Spacing.hit` | the smallest tap target |
| 64 | `16` | `Spacing.end` | after the last row of a page |
| 120 | | `Spacing.clearance` | after the last row when a field or button floats over the page's bottom |

Wider pages may use bigger whole steps (`sm:px-10` for a 40 px desktop margin). Off-grid numbers,
half steps (`1.5`, `2.5`, `3.5`) and arbitrary lengths (`pl-[4.5rem]`) are gone.

## Roles

| Role | Web | iOS | Value |
|---|---|---|---|
| Page margin | `px-page` (desktop `sm:px-10`) | `.padding(.horizontal, Spacing.page)` | 20 |
| Section gap | `mt-section`, `space-y-section` | `Spacing.section` | 40 |
| Group gap | `mt-group`, `space-y-group` | `Spacing.group` | 24 |
| Row padding | `py-row` (`py-3`) | `Spacing.rowPadding` | 12 top and bottom |
| Inline gap | `gap-inline` (`gap-3`) | `Spacing.inline` | 12 art to text |
| Title to detail | `mt-0.5` | `Spacing.hair` | 2 |
| Hit area | `size-hit`, `min-h-hit` | `Spacing.hit`, `.hitTarget()` | 44 |

## Rhythm rules

- One leading edge per page: the page margin. Rows that bleed (horizontal shelves, sticky bars) use
  `-mx-page px-page` so their content still starts on it.
- Internal space is smaller than external: 2 inside a title block, 12 inside a row, 24 between groups, 40
  between sections. A screen never uses one gap for everything.
- Rows of one kind share a height: 44 or more for a text row, 56 or more with art.
- Section header to content is 12; shelf tiles sit 16 apart (Spotify, Apple Music).
- Controls sit next to what they act on: a filter row sits directly above the list it filters.

## Tap areas

- iOS: system bars, toolbars and bordered buttons at the regular size get Apple's own hit region. A
  smaller custom control uses `.hitTarget()`, which grows the tap area to 44 × 44 without changing the
  look. Steppers in People and Server settings were 34 × 30 and now use it.
- Web: on a touch screen (`pointer: coarse`) every button, link, tab, switch, checkbox, menu item and
  option gets an invisible `::before` of at least 44 × 44 px, centred on it. Controls that hold other
  controls (a row with a button inside) are left alone, so the outer target never covers the inner one.
  Measured on a phone (390, touch) with the round's Playwright harness: Search had 13 targets under
  44 px, Release 39, Artist 4, Album 5, Review 47 and notifications 11. Now all of them have 0.

## The check

`web/test/spacing-scale.test.ts` runs in `bun test`:

1. The named roles have the same values in `index.css` and `Metrics.swift`.
2. `index.css` keeps the touch tap-area rule.
3. No half steps other than `0.5` and no arbitrary lengths in spacing utilities (`p`, `m`, `gap`,
   `space`, `scroll-m`, `scroll-p`) on web. Values that follow a safe area or a variable
   (`pb-[max(1rem,env(safe-area-inset-bottom))]`) and percentages are fine.
4. No raw numbers in iOS `spacing:`, `.padding(…)` or `EdgeInsets(…)`, other than 0. `Screens/Gallery`
   and the widget extension (which has no `Spacing`) are outside it.
5. A line may opt out with a `// spacing: <reason>` comment when the number is drawn, not spacing (an
   optical overlap, a ring outside a swatch).
6. Its baseline lists files that open PRs were editing when the scale landed, with the count they still
   have. Counts may only go down; delete a line at zero.

## The swap

Mechanical, across the app, except files open PRs touch and the web rail (`app-shell.tsx`).

- iOS: 1, 2, 3 → `hair`; 4, 5 → `xxs`; 6 → `xs` (`xxs` in a VStack); 7–10 → `xs` for stack spacing,
  10–13 → `s` for padding; 14 → `s` (`m` for horizontal padding); 16, 18 → `m`; 19, 20 → `l`; 24 → `xl`;
  28 → `xxl`; 56 → `section`; 64, 80 → `end`; 96, 120 → `clearance`.
- Web: `1.5` → `2`, `2.5` → `3`, `3.5` → `4`, except `py-3.5` → `py-3` (row padding) and `mt-1.5`,
  `space-y-1.5` → `1` (title to detail). `pl-[4.5rem]` → `pl-18`, `pt-[72px]` → `pt-18`,
  `gap-[2px]` → `gap-0.5` and so on.
